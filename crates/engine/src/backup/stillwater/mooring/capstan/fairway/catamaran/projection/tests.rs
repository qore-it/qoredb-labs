use std::fs::{self, File, OpenOptions};
use std::io;

use redb::StorageBackend;

use super::{MAX_DIRTY_BYTES, PAGE_BYTES, Usage, View, open};
use crate::backup::stillwater::CACHE;
use crate::{CommitRequest, Error, Mutation, Operation, STORE_FILE, Selector, Store};

fn pattern(pages: usize, fill: u8) -> Vec<u8> {
    let mut bytes = vec![fill; pages * PAGE_BYTES];
    for (index, page) in bytes.chunks_mut(PAGE_BYTES).enumerate() {
        page.fill(fill.wrapping_add(index as u8));
    }
    bytes
}

fn view(contents: &[u8], cap: u64) -> (tempfile::TempDir, View, Usage) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.qdb");
    fs::write(&path, contents).unwrap();
    let file = File::open(&path).unwrap();
    let (view, usage) = View::new(file, contents.len() as u64, cap);
    (dir, view, usage)
}

fn read_all(view: &View) -> Vec<u8> {
    let len = view.len().unwrap() as usize;
    let mut out = vec![0; len];
    view.read(0, &mut out).unwrap();
    out
}

#[test]
fn reads_base_ranges_and_rejects_bounds() {
    let contents = pattern(3, 0x10);
    let (_dir, view, usage) = view(&contents, MAX_DIRTY_BYTES);

    assert_eq!(view.len().unwrap(), contents.len() as u64);
    assert_eq!(read_all(&view), contents);
    assert_eq!(usage.peak_bytes(), 0);

    let mut span = vec![0; 32];
    let at = PAGE_BYTES as u64 - 7;
    view.read(at, &mut span).unwrap();
    assert_eq!(
        span.as_slice(),
        &contents[PAGE_BYTES - 7..PAGE_BYTES - 7 + 32]
    );

    let mut empty: [u8; 0] = [];
    view.read(contents.len() as u64, &mut empty).unwrap();
    assert!(view.read(contents.len() as u64, &mut [0]).is_err());
    assert!(view.read(contents.len() as u64 - 1, &mut [0, 0]).is_err());
    assert!(view.read(u64::MAX, &mut [0, 0]).is_err());
    assert!(view.read(u64::MAX, &mut empty).is_err());
    assert!(view.write(contents.len() as u64, &[1]).is_err());
    assert!(view.write(u64::MAX, &[1, 2]).is_err());
    assert!(view.write(u64::MAX, &[]).is_err());
    assert_eq!(read_all(&view), contents);
    assert_eq!(usage.peak_bytes(), 0);
}

#[test]
fn writes_merge_base_pages_and_cross_boundaries() {
    let contents = pattern(2, 0x20);
    let (_dir, view, usage) = view(&contents, 4 * PAGE_BYTES as u64);

    let at = PAGE_BYTES - 3;
    view.write(at as u64, &[9, 8, 7, 6, 5]).unwrap();
    let got = read_all(&view);
    let mut expected = contents.clone();
    expected[at..at + 5].copy_from_slice(&[9, 8, 7, 6, 5]);
    assert_eq!(got, expected);
    assert_eq!(usage.peak_bytes(), 2 * PAGE_BYTES as u64);
    let peak = usage.peak_bytes();

    view.write(10, &[1, 2]).unwrap();
    assert_eq!(usage.peak_bytes(), peak);
    let got = read_all(&view);
    assert_eq!(&got[10..12], &[1, 2]);

    view.write(0, &vec![0x5A; PAGE_BYTES]).unwrap();
    let mut page = vec![0; PAGE_BYTES];
    view.read(0, &mut page).unwrap();
    assert!(page.iter().all(|&byte| byte == 0x5A));
    assert_eq!(usage.peak_bytes(), peak);
    view.write(0, &[]).unwrap();
}

#[test]
fn resize_down_and_up_never_reveals_stale_bytes() {
    let contents = pattern(3, 0x30);
    let (_dir, view, usage) = view(&contents, 6 * PAGE_BYTES as u64);

    view.write(PAGE_BYTES as u64 + 5, &[0xAA; 10]).unwrap();
    view.write(2 * PAGE_BYTES as u64, &vec![0xBB; PAGE_BYTES])
        .unwrap();
    let peak = usage.peak_bytes();
    assert_eq!(peak, 2 * PAGE_BYTES as u64);

    let keep = PAGE_BYTES as u64 + 100;
    view.set_len(keep).unwrap();
    assert_eq!(view.len().unwrap(), keep);
    let mut head = vec![0; keep as usize];
    view.read(0, &mut head).unwrap();
    assert_eq!(&head[..PAGE_BYTES], &contents[..PAGE_BYTES]);
    assert_eq!(
        &head[PAGE_BYTES..PAGE_BYTES + 5],
        &contents[PAGE_BYTES..PAGE_BYTES + 5]
    );
    assert_eq!(&head[PAGE_BYTES + 5..PAGE_BYTES + 15], &[0xAA; 10]);
    assert_eq!(
        &head[PAGE_BYTES + 15..PAGE_BYTES + 100],
        &contents[PAGE_BYTES + 15..PAGE_BYTES + 100]
    );

    view.set_len(3 * PAGE_BYTES as u64).unwrap();
    let grown = read_all(&view);
    assert_eq!(&grown[..keep as usize], &head[..]);
    assert!(grown[keep as usize..].iter().all(|&byte| byte == 0));
    assert_eq!(usage.peak_bytes(), peak);

    view.write(0, &vec![0xCC; PAGE_BYTES]).unwrap();
    view.set_len(PAGE_BYTES as u64 / 2).unwrap();
    view.set_len(PAGE_BYTES as u64).unwrap();
    let mut page = vec![0xFF; PAGE_BYTES];
    view.read(0, &mut page).unwrap();
    assert!(page[..PAGE_BYTES / 2].iter().all(|&byte| byte == 0xCC));
    assert!(page[PAGE_BYTES / 2..].iter().all(|&byte| byte == 0));

    view.set_len(0).unwrap();
    view.set_len(2 * PAGE_BYTES as u64).unwrap();
    let blank = read_all(&view);
    assert!(blank.iter().all(|&byte| byte == 0));
}

#[test]
fn dirty_cap_fails_closed_without_partial_mutation() {
    let base = pattern(4, 0x40);
    let cap = 2 * PAGE_BYTES as u64;
    let (_dir, view, usage) = view(&base, cap);

    // Three new pages in one write exceed the cap and apply nothing.
    assert!(
        view.write(PAGE_BYTES as u64 - 1, &[0x11; PAGE_BYTES + 2])
            .is_err()
    );
    assert_eq!(read_all(&view), base);
    assert_eq!(usage.peak_bytes(), 0);

    view.write(10, &[1, 2, 3]).unwrap();
    view.write(PAGE_BYTES as u64 + 10, &[4, 5]).unwrap();
    assert_eq!(usage.peak_bytes(), cap);

    // Crossing into one new page rejects the whole write, including the
    // existing dirty page.
    assert!(view.write(2 * PAGE_BYTES as u64 - 2, &[0xEE; 4]).is_err());
    let mut expected = base.clone();
    expected[10..13].copy_from_slice(&[1, 2, 3]);
    expected[PAGE_BYTES + 10..PAGE_BYTES + 12].copy_from_slice(&[4, 5]);
    assert_eq!(read_all(&view), expected);
    assert_eq!(usage.peak_bytes(), cap);

    // Shrinking releases dirty pages; peak remains the historical high-water mark.
    view.set_len(PAGE_BYTES as u64).unwrap();
    view.set_len(3 * PAGE_BYTES as u64).unwrap();
    view.write(PAGE_BYTES as u64 + 1, &[7]).unwrap();
    assert_eq!(usage.peak_bytes(), cap);
    let mut regrown = base[..PAGE_BYTES].to_vec();
    regrown[10..13].copy_from_slice(&[1, 2, 3]);
    regrown.extend(vec![0; 2 * PAGE_BYTES]);
    regrown[PAGE_BYTES + 1] = 7;
    assert_eq!(read_all(&view), regrown);
}

#[test]
fn backing_read_errors_propagate() {
    let contents = pattern(2, 0x50);
    let (dir, view, usage) = view(&contents, 4 * PAGE_BYTES as u64);
    let path = dir.path().join("store.qdb");
    let file = OpenOptions::new().write(true).open(&path).unwrap();
    file.set_len(PAGE_BYTES as u64 / 2).unwrap();

    let mut head = vec![0; 16];
    view.read(0, &mut head).unwrap();
    assert_eq!(head.as_slice(), &contents[..16]);

    let mut out = vec![0; 16];
    assert_eq!(
        view.read(PAGE_BYTES as u64, &mut out).unwrap_err().kind(),
        io::ErrorKind::UnexpectedEof
    );
    assert_eq!(
        view.write(PAGE_BYTES as u64 + 3, &[1]).unwrap_err().kind(),
        io::ErrorKind::UnexpectedEof
    );
    assert_eq!(usage.peak_bytes(), 0);
    let mut again = vec![0; 16];
    view.read(0, &mut again).unwrap();
    assert_eq!(again.as_slice(), &contents[..16]);
}

fn put(entity: &str, payload: &str) -> Mutation {
    Mutation {
        entity: entity.to_owned(),
        event_time: Some(1),
        operation: Operation::Put {
            payload: payload.to_owned(),
        },
    }
}

fn request(id: &str, mutations: Vec<Mutation>) -> CommitRequest {
    CommitRequest {
        request_id: id.to_owned(),
        mutations,
    }
}

#[test]
fn projection_is_exclusive_and_mutations_leave_the_base_intact() -> crate::Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("source");
    let base_info = {
        let mut store = Store::create(&source, CACHE)?;
        store.commit(&request("seed", vec![put("seed", "first")]))?;
        store.info()?
    };
    let base_path = source.join(STORE_FILE);

    {
        let live = Store::open(&source, CACHE)?;
        assert!(open(&source).is_err(), "live base must refuse projection");
        drop(live);
    }

    let before = fs::read(&base_path)?;
    let (mut projection, usage) = open(&source)?;
    assert_eq!(projection.info()?, base_info);
    assert!(open(&source).is_err(), "second projection must fail");
    let cut = projection.pin(None)?;
    let first = projection
        .point(cut, "seed", Selector::Latest)?
        .ok_or(Error::Corrupt("seed missing"))?;
    assert_eq!(
        first.operation,
        Operation::Put {
            payload: "first".into()
        }
    );

    let receipt = projection.commit(&request(
        "child",
        vec![put("seed", "second"), put("added", "new")],
    ))?;
    assert_eq!(receipt.sequence, base_info.head + 1);
    assert_eq!(receipt.events, 2);
    assert_eq!(projection.info()?.head, base_info.head + 1);
    let cut = projection.pin(None)?;
    let latest = projection
        .point(cut, "seed", Selector::Latest)?
        .ok_or(Error::Corrupt("seed missing"))?;
    assert_eq!(
        latest.operation,
        Operation::Put {
            payload: "second".into()
        }
    );
    let added = projection
        .point(cut, "added", Selector::Latest)?
        .ok_or(Error::Corrupt("added missing"))?;
    assert_eq!(
        added.operation,
        Operation::Put {
            payload: "new".into()
        }
    );
    assert!(usage.peak_bytes() > 0);
    assert!(usage.peak_bytes() <= MAX_DIRTY_BYTES);
    assert_eq!(fs::read(&base_path)?, before);

    drop(projection);
    assert_eq!(fs::read(&base_path)?, before);

    let base = Store::open(&source, CACHE)?;
    assert_eq!(base.info()?, base_info);
    let cut = base.pin(None)?;
    let original = base
        .point(cut, "seed", Selector::Latest)?
        .ok_or(Error::Corrupt("seed missing"))?;
    assert_eq!(
        original.operation,
        Operation::Put {
            payload: "first".into()
        }
    );
    assert!(base.point(cut, "added", Selector::Latest)?.is_none());
    Ok(())
}
