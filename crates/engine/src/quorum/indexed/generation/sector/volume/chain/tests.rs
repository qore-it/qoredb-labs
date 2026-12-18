use super::*;
use std::fs;

pub(in crate::quorum::indexed::generation::sector::volume) fn archives(
    rows: Vec<Row>,
) -> (tempfile::TempDir, String) {
    archives_with(rows, |path, bytes| fs::write(path, bytes).unwrap())
}

pub(in crate::quorum::indexed::generation::sector::volume) fn archives_with(
    mut rows: Vec<Row>,
    store: impl Fn(&Path, &[u8]),
) -> (tempfile::TempDir, String) {
    for (i, (t, d)) in rows.iter_mut().enumerate() {
        t.id = i as u64 + 1;
        d.receipt.sequence = t.id;
    }
    let b = pack(StoreId([5; 16]), 11, &canonical(&rows).unwrap()).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    for i in 0..2 {
        let dir = tmp.path().join(i.to_string());
        fs::create_dir(&dir).unwrap();
        let write = |name: String, bytes: &[u8]| {
            store(
                &dir.join(name),
                &bytes[i * bytes.len() / 2..(i + 1) * bytes.len() / 2],
            );
        };
        for c in 0..3 {
            write(format!("{c}.root"), &b.root);
            write(format!("{c}.keys"), &b.routes);
        }
        for (j, p) in b.packs.iter().enumerate() {
            write(format!("{j}.pack"), p);
        }
    }
    (tmp, hash(&b.root))
}

fn inputs() -> Vec<Row> {
    let mut rows = super::super::tests::history();
    for (c, t) in rows.iter_mut().step_by(24).enumerate() {
        t.0.writes[0].time = if c < 64 { 28 } else { 16 };
        t.0.writes[1].time = if c < 64 { 17 } else { 18 };
        t.0.writes[1].key = 1 + (c % 2) as u8;
    }
    rows
}

#[test]
fn two_owners_one_cut_with_earlier_winner_and_exact_fallback() {
    let (tmp, pin) = archives(inputs());
    let chosen = super::super::tests::pin(&pin);
    for masks in [[0, 0], [3, 12], [17, 6]] {
        let resident = chosen.open_chain(tmp.path(), &masks, true, false).unwrap();
        let paid = chosen.open_chain(tmp.path(), &masks, false, false).unwrap();
        for i in [0, 1] {
            assert_eq!(resident.directory(i).unwrap()[11], 2);
        }
        for cut in [0, 1, 1535, 1536, 1537, 1560, 1561, 3072] {
            for key in [0, 1, 2, 93] {
                for query in [
                    Select::Latest,
                    Select::Effective(15),
                    Select::Effective(17),
                    Select::Effective(28),
                ] {
                    let a = resident.point(key, cut, query, Access::Sector).unwrap();
                    let b = paid.point(key, cut, query, Access::Page).unwrap();
                    assert_eq!(a.selection.document, b.selection.document);
                    assert_eq!(a.selection.data, b.selection.data);
                    assert_eq!(a.selection.key_reads, 0);
                }
            }
        }
        let old = resident
            .point(0, 3072, Select::Effective(30), Access::Sector)
            .unwrap();
        assert!(old.prior_won);
        assert_eq!(old.selection.document.unwrap().id.transaction, 1513);
        let later = resident
            .point(0, 1537, Select::Latest, Access::Page)
            .unwrap();
        assert_eq!(
            later
                .selection
                .document
                .unwrap()
                .previous
                .unwrap()
                .transaction,
            1513
        );
        assert!(
            resident
                .point(0, 3073, Select::Latest, Access::Sector)
                .is_err()
        );
    }
}

#[test]
fn wide_time_falls_back_and_never_changes_absence() {
    let mut rows = inputs();
    rows[0].0.writes[0].time = i32::MIN.into();
    let (tmp, digest) = archives(rows);
    let chosen = super::super::tests::pin(&digest);
    let chain = chosen.open_chain(tmp.path(), &[0, 0], true, false).unwrap();
    assert!(chain.summary(0).is_none());
    let v = chain
        .point(0, 2000, Select::Effective(-1), Access::Sector)
        .unwrap();
    assert!(v.prior_won && v.selection.key_reads > 0);
    assert_eq!(v.selection.document.unwrap().id.transaction, 1);
    assert!(
        chain
            .point(0, 2000, Select::Effective(i64::MIN), Access::Sector)
            .unwrap()
            .selection
            .document
            .is_none()
    );
}

#[test]
fn gaps_replacement_and_swapped_roots_invalidate_the_chain() {
    let (tmp, digest) = archives(inputs());
    let dir = tmp.path();
    let chosen = super::super::tests::pin(&digest);
    let open = || chosen.open_chain(dir, &[0, 0], true, false);
    let live = open().unwrap();
    assert!(chosen.open_chain(dir, &[0], true, false).is_err());
    assert!(chosen.open_chain(dir, &[0, 7], true, false).is_err());
    fs::rename(dir.join("0"), dir.join("spare")).unwrap();
    assert!(open().is_err());
    assert!(
        live.point(99, 3000, Select::Latest, Access::Sector)
            .is_err()
    );
    fs::rename(dir.join("1"), dir.join("0")).unwrap();
    fs::rename(dir.join("spare"), dir.join("1")).unwrap();
    assert!(open().is_err());
}

#[test]
fn one_column_with_three_keys_forces_exact_disk_fallback() {
    let mut rows = inputs();
    rows[24].0.writes[1].key = 4;
    let (tmp, digest) = archives(rows);
    let chosen = super::super::tests::pin(&digest);
    let chain = chosen.open_chain(tmp.path(), &[0, 0], true, false).unwrap();
    assert_eq!(chain.directory(0).unwrap()[11], 0);
    assert_eq!(chain.directory(1).unwrap()[11], 2);
    let old = chain
        .point(4, 3072, Select::Latest, Access::Sector)
        .unwrap();
    assert_eq!(old.selection.key_reads, 1);
    assert_eq!(old.selection.document.unwrap().id.transaction, 25);
    assert!(old.prior_won);
}

#[test]
fn decorrelating_time_columns_forces_paid_fallback_even_with_the_same_histograms() {
    let mut rows = inputs();
    let normal = rows[0].clone();
    for (pos, (t, d)) in rows.iter_mut().enumerate() {
        let slot = pos % 24;
        if slot >= 12 {
            continue;
        }
        (t.writes, d.verdict) = (normal.0.writes.clone(), normal.1.verdict);
        d.receipt.events = 2;
        t.reads.clear();
        for (j, w) in t.writes.iter_mut().enumerate() {
            let ordinal = 2 * slot + j;
            w.key = ordinal as u8;
            w.time = if pos < SLOTS {
                i64::from(pos / 24 == 0)
            } else {
                i64::from((pos / 24 + ordinal).is_multiple_of(64))
            };
        }
    }
    let (tmp, pin) = archives(rows);
    let chosen = super::super::tests::pin(&pin);
    let live = chosen.open_chain(tmp.path(), &[0, 0], true, false).unwrap();
    assert_eq!(live.directory(0).unwrap()[11], 1);
    let second = live.directory(1).unwrap()[11];
    assert_eq!(second, 0);
    let late = live
        .point(23, 3072, Select::Effective(1), Access::Page)
        .unwrap();
    assert_eq!(late.selection.key_reads, 1);
    assert_eq!(
        late.selection.document.unwrap().id.transaction,
        1536 + 41 * 24 + 12
    );
}
