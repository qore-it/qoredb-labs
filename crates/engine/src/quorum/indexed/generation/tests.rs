use super::*;
use std::{fs, os::unix::fs::FileExt};

pub(super) fn history() -> Series {
    let config = Config {
        domain: StoreId([5; 16]),
        generation: 1,
        design: Design::Complete,
        placement: [10, 20, 30],
    };
    let mut s = Series::new(config, 2).unwrap();
    let cut = Pin {
        domain: config.domain,
        epoch: 1,
        group: 0,
        through: 0,
        checkpoint: 2,
        commitment: s.head.digest.clone(),
    };
    for i in 0..24u64 {
        let verdict = match i % 8 {
            4 => Verdict::Conflict,
            6 => Verdict::Exists,
            7 => Verdict::ReadOnly,
            _ => Verdict::Committed,
        };
        let writes = if verdict == Verdict::ReadOnly {
            vec![]
        } else {
            (0..4)
                .map(|k| Write {
                    key: k,
                    time: 20 - (i % 6) as i64,
                    edit: Edit::Put(format!("{i:0472}")),
                })
                .collect()
        };
        let unique = if verdict == Verdict::Exists {
            vec![2]
        } else {
            vec![]
        };
        let reads = if verdict == Verdict::Conflict || verdict == Verdict::ReadOnly {
            vec![tx::Witness {
                key: 0,
                select: if verdict == Verdict::Conflict {
                    Select::Latest
                } else {
                    Select::Effective(1)
                },
                seen: None,
            }]
        } else {
            vec![]
        };
        let t = tx::Input {
            actor: 0,
            id: 100 + i,
            base: branches::View {
                branch: 0,
                policy: 0,
                cut: cut.clone(),
            },
            reads,
            spans: vec![],
            writes,
            unique,
        };
        let d = Decision {
            verdict,
            receipt: Receipt {
                store_id: config.domain,
                sequence: i + 1,
                events: if verdict == Verdict::Committed { 4 } else { 0 },
            },
        };
        s.history.push((t, d));
    }
    s
}

fn place(dir: &Path, b: &Bundle) {
    for (i, raw) in b.packs.iter().enumerate() {
        fs::write(dir.join(format!("{i}.pack")), raw).unwrap();
    }
    for i in 0..3 {
        fs::write(dir.join(format!("{i}.root")), &b.root).unwrap();
    }
}

#[test]
fn intact_and_degraded_reads_rebuild_the_same_history_and_charge_only_checked_pages() {
    let s = history();
    let canonical = s.canonical().unwrap();
    for layout in [Layout::Dense, Layout::Aligned, Layout::Slack] {
        for k in 1..=4 {
            let b = s.pack(layout, k, 1, 24).unwrap().pop().unwrap();
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path();
            place(root, &b);
            let mut reference = None;
            for missing in 0..(1u8 << (k + 2)) {
                let opened = Archive::open(root, &b.seal, missing);
                if missing.count_ones() > 2 {
                    assert!(opened.is_err());
                    continue;
                }
                let (a, rows) = opened.unwrap();
                assert_eq!(rows, canonical);
                let r = a.probe(Probe::Direct).unwrap();
                assert_eq!(r.documents.len(), 60);
                assert_eq!(r.documents[16].previous.unwrap().transaction, 4);
                assert_eq!(
                    reference.get_or_insert_with(|| r.documents.clone()),
                    &r.documents
                );
                let bill = r.finish().unwrap();
                assert_eq!(bill.requests, 60);
                assert_eq!(
                    bill.unavailable,
                    u64::from(missing.count_ones()) * (b.packs[0].len() / PAGE) as u64
                );
                assert_eq!(
                    bill.scrubbed + bill.credited + bill.unavailable,
                    ((k + 2) * b.packs[0].len() / PAGE) as u64
                );
                if missing == 0 {
                    if layout != Layout::Dense {
                        assert_eq!(bill.physical, 60);
                    }
                    let clustered = a.probe(Probe::Concentrated).unwrap().finish().unwrap();
                    assert_eq!((clustered.physical, clustered.credited), (60, 1));
                    let grouped = a.probe(Probe::Ordered8).unwrap();
                    assert_eq!(grouped.documents, *reference.as_ref().unwrap());
                    assert!(grouped.finish().unwrap().physical < bill.physical);
                }
            }
        }
    }
}

#[test]
fn the_first_version_of_a_later_generation_keeps_the_prior_version_link() {
    let s = history();
    let bundles = s.pack(Layout::Slack, 2, 3, 8).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    place(root, &bundles[1]);
    let (a, _) = Archive::open(root, &bundles[1].seal, 0).unwrap();
    assert_eq!(
        a.version(VersionId {
            transaction: 9,
            ordinal: 3
        })
        .unwrap()
        .previous,
        Some(VersionId {
            transaction: 6,
            ordinal: 3
        })
    );
    for transaction in [1, 8, 13, 15, 16, 17] {
        assert_eq!(
            a.version(VersionId {
                transaction,
                ordinal: 0
            }),
            Err(Failure::Stale)
        );
    }
    assert!(Archive::open(root, &bundles[0].seal, 0).is_err());
}

#[test]
fn an_old_audit_cannot_cover_a_changed_page_even_on_the_same_inode() {
    let s = history();
    let b = s.pack(Layout::Slack, 3, 7, 24).unwrap().pop().unwrap();
    let newer = s.pack(Layout::Slack, 3, 8, 24).unwrap().pop().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    place(root, &b);
    assert!(Archive::open(root, &newer.seal, 0).is_err());
    let (a, _) = Archive::open(root, &b.seal, 0).unwrap();
    let active = a.probe(Probe::Direct).unwrap();
    let f = fs::OpenOptions::new()
        .write(true)
        .open(root.join("0.pack"))
        .unwrap();
    f.write_all_at(b"?", 0).unwrap();
    f.set_modified(std::time::SystemTime::UNIX_EPOCH).unwrap();
    assert!(active.finish().is_err());
    assert!(a.probe(Probe::Direct).is_err());
    assert!(Archive::open(root, &b.seal, 0).is_err());
    let (a, _) = Archive::open(root, &b.seal, 1).unwrap();
    assert!(
        a.probe(Probe::Direct)
            .unwrap()
            .finish()
            .unwrap()
            .unavailable
            > 0
    );
    f.write_all_at(&b.packs[0][..PAGE], 0).unwrap();
    let (a, _) = Archive::open(root, &b.seal, 0).unwrap();
    let cold = a.probe(Probe::Concentrated).unwrap().finish().unwrap();
    assert_eq!(cold.credited, 1);
    assert_eq!(cold.unavailable, 0);
}

#[test]
fn only_the_selected_epoch_and_slot_interval_can_export_the_cold_pass() {
    let s = history();
    let sets = s.pack(Layout::Slack, 3, 4, 8).unwrap();
    let b = &sets[1];
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    place(dir, b);
    let digest = hash(&b.root);
    let mut chosen = Selection {
        domain: s.config.domain,
        epoch: 4,
        first: 8,
        positions: 8,
        root_sha256: &digest,
    };
    let direct = chosen.scan(dir, 0).unwrap();
    let lost = chosen.scan(dir, 3).unwrap();
    assert_eq!(direct.documents, lost.documents);
    assert_eq!(direct.documents.len(), 20);
    assert!(
        direct
            .documents
            .iter()
            .all(|d| d.id.transaction > 8 && d.id.transaction <= 16)
    );
    assert_eq!(
        direct.checked_pages.iter().sum::<u64>(),
        lost.checked_pages.iter().sum::<u64>() + lost.missing_pages
    );
    assert!(chosen.scan(dir, 0b111).is_err());
    chosen.first = 0;
    assert!(chosen.scan(dir, 0).is_err());
    chosen.first = 8;
    chosen.epoch = 3;
    assert!(chosen.scan(dir, 0).is_err());
    chosen.epoch = 4;
    chosen.domain = StoreId([22; 16]);
    assert!(chosen.scan(dir, 0).is_err());
}

#[test]
fn malformed_control_rows_cannot_become_new_positions_by_resealing() {
    for change in 0..3 {
        let mut s = history();
        match change {
            0 => s.history[7].1.verdict = Verdict::Committed,
            1 => s.history[4].1.verdict = Verdict::ReadOnly,
            _ => s.history[7].0.id = s.history[0].0.id,
        }
        let b = s.pack(Layout::Slack, 2, 8, 24).unwrap().pop().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        place(tmp.path(), &b);
        let selected = Selection {
            root_sha256: &hash(&b.root),
            domain: s.config.domain,
            first: 0,
            epoch: 8,
            positions: 24,
        };
        assert!(selected.scan(tmp.path(), 0).is_err());
    }
}
