use super::*;
use crate::handoff::branches::{Edit, Write};
use std::{fs::File, os::unix::fs::FileExt};

fn archive() -> Image {
    make(1)
}

pub(super) fn make(width: u8) -> Image {
    fixture(width, 3)
}

pub(super) fn fixture(width: u8, windows: usize) -> Image {
    let config = Config {
        design: Design::Complete,
        domain: StoreId([32; 16]),
        placement: [3, 4, 5],
        generation: 1,
    };
    let genesis = Head::initial(config.domain);
    let base = View {
        branch: 0,
        policy: 0,
        cut: Pin {
            domain: config.domain,
            epoch: 1,
            through: 0,
            group: 0,
            checkpoint: 2,
            commitment: genesis.digest.clone(),
        },
    };
    let mut builder = Builder {
        image: Image {
            records: vec![],
            bindings: vec![],
            anchor: Anchor {
                config,
                term: 2,
                tip: genesis.clone(),
                last: String::new(),
                bytes: 0,
            },
        },
        ids: BTreeSet::new(),
        keys: BTreeSet::new(),
    };
    let mut head = genesis;
    for g in 0..windows {
        let mut inputs = vec![];
        let mut outcomes = vec![];
        for i in 0..WIDTH {
            let n = g * WIDTH + i;
            let t = tx::Input {
                actor: 0,
                id: 100 + n as u64,
                base: base.clone(),
                reads: vec![],
                spans: vec![],
                unique: vec![],
                writes: (0..width)
                    .map(|j| Write {
                        key: n as u8 * width + j,
                        time: 10,
                        edit: Edit::Put(if width == 1 {
                            format!("value-{n}")
                        } else {
                            "d".repeat(472)
                        }),
                    })
                    .collect(),
            };
            let verdict = Verdict::Committed;
            head = head
                .advance_link(&service::staged::address(&t).unwrap(), verdict)
                .unwrap();
            outcomes.push(Decision {
                verdict,
                receipt: Receipt {
                    sequence: head.slot,
                    store_id: config.domain,
                    events: width.into(),
                },
            });
            inputs.push(t);
        }
        let batch = Batch {
            outcomes,
            reused: vec![false; WIDTH],
            work: ValidationWork::default(),
        };
        builder.append(&inputs, &batch, &head).unwrap();
    }
    builder.image
}

pub(super) fn copy(image: &Image) -> File {
    thread_local! { static ROOT:tempfile::TempDir=tempfile::tempdir().unwrap(); }
    let file = ROOT.with(|root| {
        let n = root.path().read_dir().unwrap().count();
        File::create_new(root.path().join(n.to_string())).unwrap()
    });
    file.write_all_at(&image.records.concat(), 0).unwrap();
    file
}

#[test]
fn valid_directory_is_not_a_vote_for_a_torn_body() {
    let image = make(4);
    let file = copy(&image);
    for (g, record) in image.records.iter().enumerate() {
        assert_eq!(record.len(), 6 * PAGE);
        let offset = (g * record.len()) as u64;
        let mut route_only = 0;
        for mask in 0..64 {
            let mut content = record.clone();
            for (page, bytes) in content.as_chunks_mut::<PAGE>().0.iter_mut().enumerate() {
                if mask & (1 << page) == 0 {
                    bytes.fill(0xa5);
                }
            }
            file.write_all_at(&content, offset).unwrap();
            let reader = Reader::open(file.try_clone().unwrap(), &image.anchor);
            assert_eq!(reader.is_ok(), mask & 1 != 0);
            if let Ok(mut r) = reader {
                let valid = r.verify().is_ok();
                assert_eq!(valid, mask == 63);
                route_only += usize::from(!valid);
                if mask == 1 {
                    let key = (32 * g) as u8;
                    assert_eq!(r.point(24, key, Select::Latest), Err(Failure::Corrupt));
                    assert_eq!(r.feed(24), Err(Failure::Corrupt));
                }
            }
        }
        assert_eq!(route_only, 31);
    }
}

#[test]
fn directory_proves_absence_and_a_hit_reads_only_one_bound_transcript() {
    let image = archive();
    let mut r = Reader::open(copy(&image), &image.anchor).unwrap();
    assert_eq!(r.directory_bytes(), 3 * 4096);
    assert!(r.point(1, 1, Select::Latest).unwrap().is_none());
    assert!(r.point(24, 1, Select::Effective(9)).unwrap().is_none());
    assert!(r.point(24, 45, Select::Latest).unwrap().is_none());
    assert_eq!(r.take_bytes(), 0);
    assert_eq!(
        r.point(24, 1, Select::Effective(10))
            .unwrap()
            .unwrap()
            .id
            .transaction,
        2
    );
    assert_eq!(r.take_bytes(), image.bindings[1].1.len() as u64);
    assert_eq!(
        r.retry(24, 101, &image.bindings[0].1),
        Err(Failure::Invalid)
    );
    assert_eq!(r.retry(1, 101, &image.bindings[1].1), Ok(None));
    assert_eq!(r.feed(25), Err(Failure::Stale));
    assert_eq!(r.feed(24).unwrap().len(), 24);
}

#[test]
fn missing_body_is_not_an_absent_key_and_cannot_donate_coverage() {
    let image = archive();
    let file = copy(&image);
    file.write_all_at(b"!", PAGE as u64).unwrap();
    let mut r = Reader::open(file, &image.anchor).unwrap();
    assert_eq!(r.verify(), Err(Failure::Corrupt));
    assert_eq!(r.point(24, 0, Select::Latest), Err(Failure::Corrupt));
    assert_eq!(r.feed(24), Err(Failure::Corrupt));
    assert_eq!(
        r.retry(24, 100, &image.bindings[0].1),
        Err(Failure::Corrupt)
    );
    assert_eq!(r.repair_copy(&copy(&image), 0), Err(Failure::Corrupt));
}

#[test]
fn a_pinned_tip_rejects_holes_substitution_and_a_rehashed_directory_omission() {
    let image = archive();
    let wrong = copy(&image);
    wrong.write_all_at(&image.records[1], 0).unwrap();
    assert!(Reader::open(wrong, &image.anchor).is_err());
    let last = (2 * image.records[0].len()) as u64;
    let truncated = copy(&image);
    truncated.set_len(last).unwrap();
    assert!(Reader::open(truncated, &image.anchor).is_err());
    let changed = copy(&image);
    let mut r = Reader::open(copy(&image), &image.anchor).unwrap();
    let index = &mut r.sections[2].index;
    index.keys.pop();
    index.requests.last_mut().unwrap().4 = Verdict::Conflict;
    index.check().unwrap();
    changed.write_all_at(&index.page().unwrap(), last).unwrap();
    assert!(Reader::open(changed, &image.anchor).is_err());
}

#[test]
fn one_prior_gap_plus_even_one_unresolved_position_is_over_budget() {
    let image = archive();
    let donor = Reader::open(copy(&image), &image.anchor).unwrap();
    let hole = copy(&image);
    hole.write_all_at(&[0; PAGE], 0).unwrap();
    assert!(Reader::open(hole.try_clone().unwrap(), &image.anchor).is_err());
    for debt in 1..=8 {
        let c = donor.repair_copy(&hole, debt).unwrap();
        assert_eq!(
            c,
            Coverage {
                positions: 8 + u64::from(debt),
                transferred: 0,
                restored: false
            }
        );
        assert!(Reader::open(hole.try_clone().unwrap(), &image.anchor).is_err());
    }
    assert_eq!(donor.repair_copy(&hole, 9), Err(Failure::Limit));
    assert_eq!(
        donor.repair_copy(&hole, 0).unwrap(),
        Coverage {
            positions: 8,
            transferred: 4096,
            restored: true
        }
    );
    hole.write_all_at(&[0; PAGE], image.anchor.bytes - PAGE as u64)
        .unwrap();
    assert_eq!(
        donor.repair_copy(&hole, 8).unwrap(),
        Coverage {
            positions: 8,
            transferred: 4096,
            restored: true
        }
    );
}
