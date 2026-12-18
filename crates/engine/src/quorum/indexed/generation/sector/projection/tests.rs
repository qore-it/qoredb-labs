use super::*;
use std::fs;

fn history(times: [i64; 3]) -> Vec<Row> {
    let mut s = super::super::super::tests::history();
    for (i, (t, _)) in s.history.iter_mut().enumerate() {
        for w in &mut t.writes {
            w.time = times[i / 8];
        }
    }
    s.history
}

fn install(rows: &[Row], k: usize) -> (tempfile::TempDir, String) {
    let f = pack(StoreId([5; 16]), k, 9, &canonical(&rows).unwrap()).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    for (i, b) in f.packs.iter().enumerate() {
        fs::write(tmp.path().join(format!("{i}.pack")), b).unwrap();
    }
    for i in 0..3 {
        fs::write(tmp.path().join(format!("{i}.keys")), &f.routes).unwrap();
        fs::write(tmp.path().join(format!("{i}.root")), &f.root).unwrap();
    }
    (tmp, hash(&f.root))
}

fn open(dir: &Path, digest: &str, k: usize, mask: u8) -> Result<Lookup> {
    let choice = Choice {
        domain: StoreId([5; 16]),
        epoch: 9,
        k,
        positions: 24,
        root_sha256: digest,
    };
    let (reader, source) = choice.acquire(dir, mask, false)?;
    Lookup::build(reader, &source)
}

fn point(key: u8, through: u64, select: Select) -> Request {
    Request::Point {
        key,
        through,
        select,
    }
}

#[test]
fn all_survivor_sets_recover_partial_periods_ties_and_predecessors() {
    for k in [2, 3] {
        let rows = history([17, 13, 17]);
        let (tmp, pin) = install(&rows, k);
        for mask in 0u8..1 << (k + 2) {
            let got = open(tmp.path(), &pin, k, mask);
            if mask.count_ones() > 2 {
                assert!(got.is_err());
                continue;
            }
            let l = got.unwrap();
            assert!(l.folded());
            for cut in 0..=24 {
                for select in [Select::Latest, Select::Effective(16), Select::Effective(17)] {
                    let expected = (0..cut)
                        .filter(|&i| rows[i].1.verdict == Verdict::Committed)
                        .filter(|&i| {
                            select != Select::Effective(16) || rows[i].0.writes[2].time <= 16
                        })
                        .max_by_key(|&i| {
                            if select == Select::Latest {
                                0
                            } else {
                                rows[i].0.writes[2].time
                            }
                        });
                    let answer = l
                        .query(point(2, cut as u64, select), Access::Sector)
                        .unwrap();
                    assert_eq!(answer.routes, 0);
                    assert_eq!(
                        answer.document.as_ref().map(|d| d.id.transaction),
                        expected.map(|i| i as u64 + 1)
                    );
                    if let Some(doc) = answer.document {
                        let exact = l.query(Request::Version(doc.id), Access::Page).unwrap();
                        assert_eq!(Some(doc), exact.document);
                        assert_eq!(answer.data, exact.data);
                    } else {
                        assert_eq!(answer.data, [0; 5]);
                    }
                }
            }
            let last = l
                .query(point(2, 24, Select::Latest), Access::Sector)
                .unwrap()
                .document
                .unwrap();
            assert_eq!(last.previous.unwrap().transaction, 20);
            assert!(
                l.query(point(71, 24, Select::Latest), Access::Sector)
                    .unwrap()
                    .document
                    .is_none()
            );
            assert!(
                l.query(point(1, 25, Select::Latest), Access::Sector)
                    .is_err()
            );
            assert!(l.query(point(1, 0, Select::All), Access::Sector).is_err());
            for (transaction, ordinal) in [(0, 0), (5, 0), (7, 2), (8, 0), (1, 4), (25, 0)] {
                assert!(
                    l.query(
                        Request::Version(VersionId {
                            transaction,
                            ordinal
                        }),
                        Access::Sector
                    )
                    .is_err()
                );
            }
        }
    }
}

#[test]
fn constant_and_full_signed_deltas_are_exact() {
    for times in [[-42; 3], [i32::MAX as i64, i32::MIN as i64, -1]] {
        let (tmp, pin) = install(&history(times), 3);
        let l = open(tmp.path(), &pin, 3, 0).unwrap();
        assert!(l.folded());
        for (i, time) in times.into_iter().enumerate() {
            let v = l
                .query(point(0, 8 * i as u64 + 1, Select::Latest), Access::Sector)
                .unwrap();
            assert_eq!(v.document.unwrap().time, time);
        }
    }
}

#[test]
fn a_last_group_exception_falls_back_to_a_paid_route() {
    for change in 0..3 {
        let mut rows = history([17, 13, 17]);
        match change {
            0 => rows[21].0.writes[3].time = 18,
            1 => rows[21].0.writes[3].key = 5,
            _ => {
                rows[21].0.writes.pop();
                rows[21].1.receipt.events = 3;
            }
        }
        let (tmp, pin) = install(&rows, 3);
        let l = open(tmp.path(), &pin, 3, 3).unwrap();
        assert!(!l.folded());
        let v = l
            .query(
                point(if change == 1 { 5 } else { 3 }, 24, Select::Latest),
                Access::Sector,
            )
            .unwrap();
        assert_eq!(v.routes, 1);
        let d = v.document.unwrap();
        assert_eq!(d.id.transaction, if change == 2 { 20 } else { 22 });
        assert_eq!(d.time, if change == 0 { 18 } else { 17 });
    }
}

#[test]
fn replaced_route_revokes_even_a_negative_answer_and_reopen_rechecks() {
    let (tmp, pin) = install(&history([4, 1, 3]), 2);
    let path = tmp.path().join("0.keys");
    let live = open(tmp.path(), &pin, 2, 0).unwrap();
    let mut original = fs::read(&path).unwrap();
    original[0] ^= 1;
    let next = tmp.path().join("replacement");
    fs::write(&next, &original).unwrap();
    fs::rename(next, &path).unwrap();
    assert!(
        live.query(point(99, 24, Select::Latest), Access::Sector)
            .is_err()
    );
    assert!(open(tmp.path(), &pin, 2, 0).is_err());
    assert!(open(tmp.path(), &pin, 2, 1).unwrap().folded());
}
