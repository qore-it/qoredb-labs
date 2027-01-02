use super::super::{Batch, CELLS, CURSOR, Image, Overlay, Tip, decode, encoded, prepare};
use crate::backup::stillwater::mooring::{BAD, CACHE, Reply, digest, provision, put};
use crate::backup::{Report, ensure};
use crate::error::StorageResult;
use crate::{CommitRequest, Result, Store};
use redb::{ReadableDatabase, ReadableTable, ReadableTableMetadata};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

fn setup(root: &Path) -> Result<Report> {
    let mut db = Store::create(root.join("source"), CACHE)?;
    db.commit(&CommitRequest {
        request_id: "one".into(),
        mutations: vec![put("first", 1)],
    })?;
    let info = db.info()?;
    drop(db);
    provision(root, info)
}

fn records(root: &Path, count: u64) -> Result<(Tip, Vec<Image>)> {
    let base = setup(root)?;
    let mut db = Store::open(root.join("source"), CACHE)?;
    let old = db.pin(Some(0))?;
    let initial = Tip {
        base: base.sha256.clone(),
        n: 0,
        hash: base.sha256.clone(),
    };
    let mut tip = initial.clone();
    let mut replies: Vec<Reply> = Vec::new();
    let mut images = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let (image, reply, _) = prepare(&mut db, old, 64, &tip, &replies)?;
        tip = image.tip.clone();
        replies.push(reply);
        images.push(image);
    }
    Ok((initial, images))
}

fn expected(images: &[Image]) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut rows = BTreeMap::new();
    for image in images {
        let batch: Batch = decode(&image.body)?;
        for row in &batch.rows {
            rows.insert(row.key(), encoded(row)?);
        }
    }
    Ok(rows)
}

type State = (Tip, u64, BTreeMap<String, Vec<u8>>);

fn persisted(index: &Overlay) -> Result<State> {
    let read = index.db.begin_read().storage()?;
    let cells = read.open_table(CELLS).storage()?;
    let mut rows = BTreeMap::new();
    for pair in cells.iter().storage()? {
        let (key, value) = pair.storage()?;
        rows.insert(key.value().to_owned(), value.value().to_vec());
    }
    let meta = read.open_table(CURSOR).storage()?;
    let (tip, count): (Tip, u64) = decode(meta.get(0).storage()?.ok_or(BAD)?.value())?;
    ensure(cells.len().storage()? == count, BAD)?;
    Ok((tip, count, rows))
}

#[test]
fn group_folds_generated_postimages_and_reopens() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let (initial, images) = records(root, 11)?;
    let expected_rows = expected(&images)?;
    let last = images.last().ok_or(BAD)?.tip.clone();
    let dir = root.join("group");
    fs::create_dir(&dir)?;
    let mut index = Overlay::new(&dir, initial.clone())?;
    for chunk in images.chunks(4) {
        index.apply_group(chunk)?;
    }
    assert_eq!(index.cursor, last);
    assert_eq!(index.rows, expected_rows.len() as u64);
    let (tip, count, rows) = persisted(&index)?;
    assert_eq!((tip, count), (last.clone(), expected_rows.len() as u64));
    assert_eq!(rows, expected_rows);
    drop(index);
    let reopened = Overlay::open(&dir)?;
    assert_eq!(reopened.cursor, last);
    assert_eq!(reopened.rows, expected_rows.len() as u64);

    let single_dir = root.join("single");
    fs::create_dir(&single_dir)?;
    let mut single = Overlay::new(&single_dir, initial)?;
    for image in &images {
        single.apply_image(&image.body, &image.tip, false)?;
    }
    drop(single);
    let single = Overlay::open(&single_dir)?;
    assert_eq!(single.cursor, last);
    assert_eq!(single.rows, expected_rows.len() as u64);
    Ok(())
}

#[test]
fn repeated_keys_keep_the_last_value_and_reopen() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let (initial, images) = records(root, 7)?;
    let mut seen: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut changed = false;
    for image in &images[..4] {
        let batch: Batch = decode(&image.body)?;
        for row in &batch.rows {
            let value = encoded(row)?;
            if let Some(prior) = seen.insert(row.key(), value.clone()) {
                changed |= prior != value;
            }
        }
    }
    assert!(changed);
    let first = expected(&images[..4])?;
    let all = expected(&images)?;
    assert_ne!(first, all);
    let last = images.last().ok_or(BAD)?.tip.clone();
    let dir = root.join("repeated");
    fs::create_dir(&dir)?;
    let mut index = Overlay::new(&dir, initial)?;
    index.apply_group(&images[..4])?;
    assert_eq!(persisted(&index)?.2, first);
    index.apply_group(&images[4..])?;
    let (tip, count, rows) = persisted(&index)?;
    assert_eq!(tip, last);
    assert_eq!(count, all.len() as u64);
    assert_eq!(rows, all);
    assert_eq!(index.cursor, last);
    assert_eq!(index.rows, all.len() as u64);
    drop(index);
    let reopened = Overlay::open(&dir)?;
    assert_eq!(reopened.cursor, last);
    assert_eq!(reopened.rows, all.len() as u64);
    Ok(())
}

#[test]
fn sizes_one_through_four_and_partial_final_folds_match() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let (initial, images) = records(root, 7)?;
    let all = expected(&images)?;
    let last = images.last().ok_or(BAD)?.tip.clone();
    let plans: &[&[usize]] = &[
        &[4, 3],
        &[4, 2, 1],
        &[3, 2, 2],
        &[2, 2, 2, 1],
        &[1, 1, 1, 1, 1, 1, 1],
    ];
    for (i, plan) in plans.iter().enumerate() {
        let dir = root.join(format!("fold-{i}"));
        fs::create_dir(&dir)?;
        let mut index = Overlay::new(&dir, initial.clone())?;
        let mut at = 0;
        for &size in *plan {
            let end = at + size;
            index.apply_group(&images[at..end])?;
            at = end;
        }
        assert_eq!(at, images.len());
        let (tip, count, rows) = persisted(&index)?;
        assert_eq!(tip, last);
        assert_eq!(count, all.len() as u64);
        assert_eq!(rows, all);
        drop(index);
        let reopened = Overlay::open(&dir)?;
        assert_eq!(reopened.cursor, last);
        assert_eq!(reopened.rows, all.len() as u64);
    }
    Ok(())
}

#[test]
fn reject_bad_input_without_partial_update() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let (initial, images) = records(root, 6)?;
    let dir = root.join("reject");
    fs::create_dir(&dir)?;
    let mut index = Overlay::new(&dir, initial.clone())?;
    let before = persisted(&index)?;
    index.rows += 1;
    assert!(index.apply_group(&images[..1]).is_err());
    index.rows = 0;
    assert_eq!(persisted(&index)?, before);

    assert!(index.apply_group(&[]).is_err());
    assert!(index.apply_group(&images[..5]).is_err());
    assert_eq!(persisted(&index)?, before);

    assert!(
        index
            .apply_group(&[images[1].clone(), images[0].clone()])
            .is_err()
    );
    assert_eq!(persisted(&index)?, before);
    assert!(
        index
            .apply_group(&[images[0].clone(), images[2].clone()])
            .is_err()
    );
    assert_eq!(persisted(&index)?, before);
    assert!(
        index
            .apply_group(&[images[0].clone(), images[0].clone()])
            .is_err()
    );
    assert_eq!(persisted(&index)?, before);

    let mut bad = images[0].clone();
    let byte = bad.body.len() - 1;
    bad.body[byte] ^= 1;
    assert!(index.apply_group(&[bad]).is_err());
    assert_eq!(persisted(&index)?, before);

    let mut bad = images[0].clone();
    bad.tip.hash = digest(b"tampered");
    assert!(index.apply_group(&[bad]).is_err());
    assert_eq!(persisted(&index)?, before);

    let mut bad = images[0].clone();
    bad.tip.n += 1;
    bad.tip.hash = digest(&bad.body);
    assert!(index.apply_group(&[bad]).is_err());
    assert_eq!(persisted(&index)?, before);

    let mut bad = images[0].clone();
    bad.tip.base = "foreign".into();
    assert!(index.apply_group(&[bad]).is_err());
    assert_eq!(persisted(&index)?, before);

    let mut batch: Batch = decode(&images[0].body)?;
    batch.prior.hash = "foreign".into();
    let body = encoded(&batch)?;
    let bad = Image {
        tip: Tip {
            base: images[0].tip.base.clone(),
            n: images[0].tip.n,
            hash: digest(&body),
        },
        body,
    };
    assert!(index.apply_group(&[bad]).is_err());
    assert_eq!(persisted(&index)?, before);

    let batch: Batch = decode(&images[0].body)?;
    let body = encoded(&Batch {
        prior: batch.prior,
        rows: vec![],
    })?;
    let bad = Image {
        tip: Tip {
            base: images[0].tip.base.clone(),
            n: images[0].tip.n,
            hash: digest(&body),
        },
        body,
    };
    assert!(index.apply_group(&[bad]).is_err());
    assert_eq!(persisted(&index)?, before);

    let mut later = images[1].clone();
    let byte = later.body.len() - 1;
    later.body[byte] ^= 1;
    assert!(index.apply_group(&[images[0].clone(), later]).is_err());
    assert_eq!(persisted(&index)?, before);
    assert_eq!((index.cursor.clone(), index.rows), (initial.clone(), 0));

    index.apply_group(&images[..2])?;
    let after = persisted(&index)?;
    let memory = (index.cursor.clone(), index.rows);
    assert!(index.apply_group(&images[..2]).is_err());
    assert_eq!(persisted(&index)?, after);
    assert_eq!((index.cursor.clone(), index.rows), memory);
    drop(index);
    let reopened = Overlay::open(&dir)?;
    assert_eq!((reopened.cursor, reopened.rows), memory);
    let read = reopened.db.begin_read().storage()?;
    assert_eq!(read.open_table(CURSOR).storage()?.len().storage()?, 1);
    Ok(())
}
