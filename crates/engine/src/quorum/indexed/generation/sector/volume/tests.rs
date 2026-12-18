use super::*;
use std::fs;

pub(super) fn history() -> Vec<Row> {
    let series = super::super::super::tests::history();
    let mut rows = vec![];
    for i in 0..SLOTS * 2 {
        let visible = i % 24 == 0;
        let (mut t, mut d) = series.history[if visible { 0 } else { 7 }].clone();
        t.id = i as u64 + 1;
        d.receipt.sequence = t.id;
        if visible {
            t.writes.truncate(2);
            d.receipt.events = 2;
            for w in &mut t.writes {
                w.time = if i < SLOTS { 17 } else { 11 };
            }
            if i >= SLOTS {
                t.writes[1].key = 2;
            }
            if i == SLOTS + 48 {
                t.writes[1].time = 7;
            }
            if i == SLOTS + 72 {
                t.writes[0].time = 17;
            }
        }
        rows.push((t, d));
    }
    rows
}

fn fixture(rows: &[Row]) -> (tempfile::TempDir, Files) {
    let b = pack(StoreId([5; 16]), 11, &canonical(&rows).unwrap()).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    for (i, p) in b.packs.iter().enumerate() {
        fs::write(tmp.path().join(format!("{i}.pack")), p).unwrap();
    }
    for i in 0..3 {
        fs::write(tmp.path().join(format!("{i}.keys")), &b.routes).unwrap();
        fs::write(tmp.path().join(format!("{i}.root")), &b.root).unwrap();
    }
    (tmp, b)
}

pub(super) fn pin(digest: &str) -> PinSet<'_> {
    PinSet {
        domain: StoreId([5; 16]),
        epoch: 11,
        generations: 2,
        root_sha256: digest,
    }
}

#[test]
fn a_later_segment_may_lose_to_an_earlier_time_or_win_a_tie() {
    let (tmp, b) = fixture(&history());
    let digest = hash(&b.root);
    for mask in (0..32u8).filter(|m| m.count_ones() <= 2) {
        for patched in [true, false] {
            let live = pin(&digest)
                .acquire(tmp.path(), mask, patched, false)
                .unwrap();
            let get = |key, through, sel| live.point(key, through, sel, Access::Sector).unwrap();
            let first = get(0, 1537, Select::Latest).document.unwrap();
            assert_eq!(first.id.transaction, 1537);
            assert_eq!(first.previous.unwrap().transaction, 1513);
            let older = get(0, 1608, Select::Effective(19));
            assert_eq!(older.key_reads, if patched { 0 } else { 2 });
            assert_eq!(older.document.unwrap().id.transaction, 1513);
            assert_eq!(
                get(0, 1609, Select::Effective(19))
                    .document
                    .unwrap()
                    .id
                    .transaction,
                1609
            );
            assert_eq!(
                get(1, 3072, Select::Latest)
                    .document
                    .unwrap()
                    .id
                    .transaction,
                1513
            );
            assert!(get(2, 1584, Select::Effective(9)).document.is_none());
            assert_eq!(get(2, 1585, Select::Effective(9)).document.unwrap().time, 7);
            assert!(get(0, 0, Select::Latest).document.is_none());
            assert!(get(99, 3072, Select::Latest).document.is_none());
            assert!(live.point(0, 3073, Select::Latest, Access::Page).is_err());
        }
    }
    assert!(pin(&digest).acquire(tmp.path(), 7, true, false).is_err());
}

#[test]
fn an_omitted_or_reordered_segment_is_not_negative_evidence() {
    let (tmp, b) = fixture(&history());
    let digest = hash(&b.root);
    let mut s = pin(&digest);
    s.generations = 1;
    assert!(s.acquire(tmp.path(), 0, false, false).is_err());
    s.generations = 2;
    let mut root = b.root.clone();
    root.rotate_left(ROOT);
    fs::write(tmp.path().join("0.root"), &root).unwrap();
    assert!(s.acquire(tmp.path(), 0, false, false).is_err());
    assert!(
        pin(&hash(&root))
            .acquire(tmp.path(), 0, true, false)
            .is_err()
    );
    let live = s.acquire(tmp.path(), 1, true, false).unwrap();
    let path = tmp.path().join("2.pack");
    let mut bytes = b.packs[2].clone();
    bytes[0] ^= 1;
    fs::write(path, bytes).unwrap();
    assert!(
        live.point(99, 3000, Select::Latest, Access::Sector)
            .is_err()
    );
    assert!(s.acquire(tmp.path(), 1, true, false).is_err());
    assert!(s.acquire(tmp.path(), 5, true, false).is_ok());
}

#[test]
fn mixed_routes_fall_back_per_generation_without_losing_prior_answers() {
    for case in 0..3 {
        let mut rows = history();
        match case {
            0 => rows[SLOTS + 96].0.writes[1].time = -13,
            1 => {
                rows[SLOTS + 96].0.writes.pop();
                rows[SLOTS + 96].1.receipt.events = 1;
            }
            _ => {
                for row in rows[SLOTS..].iter_mut().step_by(24) {
                    row.0.writes[1].time = 5;
                }
            }
        }
        let (tmp, b) = fixture(&rows);
        let live = pin(&hash(&b.root))
            .acquire(tmp.path(), 3, true, false)
            .unwrap();
        let prior = live
            .point(0, 3072, Select::Effective(17), Access::Sector)
            .unwrap();
        assert_eq!(prior.document.unwrap().id.transaction, 1609);
        assert_eq!(prior.key_reads, 1);
        let cross = live
            .point(0, 1608, Select::Effective(19), Access::Sector)
            .unwrap();
        assert_eq!(cross.document.unwrap().id.transaction, 1513);
        assert_eq!((cross.key_reads, cross.considered), (1, 2));
        let changed = live.point(2, 1633, Select::Latest, Access::Page).unwrap();
        assert_eq!(changed.document.unwrap().time, [-13, 11, 5][case]);
        assert_eq!(changed.key_reads, 1);
    }
}

#[test]
fn duplicating_a_request_id_across_segments_is_not_a_new_decision() {
    let mut rows = history();
    rows[SLOTS].0.id = rows[0].0.id;
    assert!(pack(StoreId([5; 16]), 11, &canonical(&rows).unwrap()).is_err());
}
