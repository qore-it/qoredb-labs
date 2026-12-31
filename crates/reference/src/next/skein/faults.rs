use super::{LIMIT, Policy};
use crate::next::{
    Encoding, Engine, Error, IndexLayout, Layout, Placement, Submission, catalog::Session, crash,
    packs::Address, tree::tuck::Capture,
};
use qoredb::{Mutation, Operation, TransactionRequest};
use std::{fs, os::unix::fs::FileExt, path::Path};

const ARMS: [Policy; 5] = [
    Policy::Off,
    Policy::Triple,
    Policy::OneTwo,
    Policy::TwoOne,
    Policy::Singles,
];

fn request(id: &str, keys: &[&str], bytes: usize) -> TransactionRequest {
    TransactionRequest {
        request_id: id.into(),
        conditions: vec![],
        mutations: keys
            .iter()
            .map(|key| Mutation {
                entity: (*key).into(),
                event_time: None,
                operation: Operation::Put {
                    payload: "x".repeat(bytes),
                },
            })
            .collect(),
    }
}

fn create(path: &Path, policy: Policy, bytes: usize) -> Engine {
    let mut db = Engine::create_with_index(Layout::local(path), IndexLayout::Paired).unwrap();
    db.disk.skein = policy;
    let base = db.pin("main", None).unwrap();
    let group = ["a", "b", "c"].map(|key| Submission {
        base: base.clone(),
        request: request(key, &[key], bytes),
    });
    let rows = db.transact_batch(&group).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(db.work().switches, 1);
    assert_eq!(db.info().unwrap().packs, policy.widths().len() as u64);
    let tip = db.pin("main", None).unwrap();
    db.transact(&tip, &request("tip", &["other"], 1)).unwrap();
    db
}

fn address(db: &mut Engine, position: u64) -> Address {
    db.run(|s| s.address(position)).unwrap()
}

// Damage the same logical member in every layout, not the whole file
// whose size and neighbouring records change with the partition.
fn damage(path: &Path, position: u64) {
    let before = fs::read(path).unwrap();
    let mut rows: Vec<crate::next::Decision> = serde_json::from_slice(&before).unwrap();
    let row = rows.iter_mut().find(|r| r.position == position).unwrap();
    let Operation::Put { payload } = &mut row.events[0].operation else {
        panic!("expected generated put")
    };
    payload.replace_range(..1, "y");
    let after = serde_json::to_vec(&rows).unwrap();
    assert_eq!(before.len(), after.len());
    let offset = before.iter().zip(&after).position(|(a, b)| a != b).unwrap();
    assert_eq!(&before[offset + 1..], &after[offset + 1..]);
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.write_all_at(&after[offset..=offset], offset as u64)
        .unwrap();
    file.sync_all().unwrap();
    assert_eq!(fs::read(path).unwrap(), after);
}

#[test]
fn earlier_member_and_neighbour_loss_have_different_boundaries() {
    let mut changed = 0;
    for policy in ARMS {
        for victim in [1, 2, 3] {
            let tmp = tempfile::tempdir().unwrap();
            let mut db = create(&tmp.path().join("member"), policy, 10);
            let base = db.pin("main", None).unwrap();
            let req = request("next", &["a"], 2);
            let expected = db.preview(&base, &req).unwrap();
            let before = db.info().unwrap();
            let lost = address(&mut db, victim);
            let same = address(&mut db, 1) == lost;
            damage(&lost.primary.path(&db.disk.layout), victim);
            let fallbacks = db.work().fallback_reads;
            assert_eq!(db.preview(&base, &req).unwrap(), expected);
            assert_eq!(db.work().fallback_reads - fallbacks, u64::from(same));
            damage(&lost.replica.path(&db.disk.layout), victim);
            let result = db.preview(&base, &req);
            if same {
                assert!(matches!(result, Err(Error::Corrupt(_))));
            } else {
                assert_ne!(victim, 1);
                assert_eq!(result.unwrap(), expected);
                changed += 1;
            }
            assert_eq!(db.info().unwrap(), before);
            assert!(db.get(&base, ["a", "b", "c"][victim as usize - 1]).is_err());
            assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
        }
    }
    assert_eq!(changed, 5);
}

#[test]
fn mixing_surviving_copies_does_not_reproduce_whole_copy_refusal() {
    for policy in ARMS {
        let tmp = tempfile::tempdir().unwrap();
        let mut db = create(&tmp.path().join("mixed"), policy, 10);
        let base = db.pin("main", None).unwrap();
        let req = request("all", &["a", "b", "c"], 2);
        let expected = db.preview(&base, &req).unwrap();
        let first = address(&mut db, 1);
        let last = address(&mut db, 3);
        damage(&first.primary.path(&db.disk.layout), 1);
        damage(&last.replica.path(&db.disk.layout), 3);
        let planned = db.preview(&base, &req);
        if policy.widths().len() == 1 {
            assert!(matches!(planned, Err(Error::Corrupt(_))));
        } else {
            assert_eq!(planned.unwrap(), expected);
        }
        assert_eq!(db.info().unwrap().decisions, 4);
    }
}

#[test]
fn reuse_does_not_detect_a_new_loss_inside_the_call() {
    for policy in [Policy::Off, Policy::Triple] {
        let tmp = tempfile::tempdir().unwrap();
        let mut db = create(&tmp.path().join("within"), policy, 10);
        let old = address(&mut db, 1);
        {
            let mut view = Session::new(&mut db.disk, &db.head);
            assert_eq!(view.decision(1).unwrap().position, 1);
            for pin in [old.primary, old.replica] {
                fs::remove_file(pin.path(&view.disk.layout)).unwrap();
            }
            let next = view.decision(3);
            if policy == Policy::Triple {
                assert_eq!(next.unwrap().position, 3);
            } else {
                assert!(matches!(next, Err(Error::Corrupt(_))));
            }
            assert!(!view.dirty());
        }
        assert!(matches!(db.decision(3), Err(Error::Corrupt(_))));
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    }
}

#[test]
fn oversize_bypasses_and_a_small_entry_is_not_carried_between_calls() {
    for bytes in [32, LIMIT as usize] {
        let tmp = tempfile::tempdir().unwrap();
        let mut db = create(&tmp.path().join("size"), Policy::Triple, bytes);
        let pin = db.pin("main", None).unwrap();
        for _ in 0..2 {
            db.disk.capture = Some(Capture::default());
            let plan = db
                .preview(&pin, &request("later", &["a", "b", "c"], 1))
                .unwrap();
            assert_eq!(plan.events.len(), 3);
            let trace = db.disk.capture.take().unwrap();
            assert!(trace.skein.peak <= LIMIT);
            let counts = (trace.packs.len(), trace.skein.hits, trace.skein.bypass);
            assert_eq!(counts, if bytes == 32 { (1, 2, 0) } else { (3, 0, 3) });
        }
    }
}

#[test]
fn capacity_is_shared_across_all_admitted_packs() {
    let tmp = tempfile::tempdir().unwrap();
    let mut db = create(&tmp.path().join("many"), Policy::Singles, 24 * 1024);
    db.disk.capture = Some(Capture::default());
    db.run(|s| {
        for i in [1, 2, 3, 3, 2, 1] {
            assert_eq!(s.decision(i)?.position, i);
        }
        Ok(())
    })
    .unwrap();
    let t = db.disk.capture.take().unwrap();
    assert_eq!((t.packs.len(), t.skein.bypass, t.skein.hits), (4, 2, 2));
    assert_eq!(t.skein.peak, t.packs[0].bytes + t.packs[1].bytes);
    assert!(t.skein.peak <= LIMIT && t.skein.peak + t.packs[2].bytes > LIMIT);
}

#[test]
fn move_checks_the_new_location_and_retires_only_its_pack() {
    for policy in ARMS {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("move");
        let mut db = create(&root, policy, 10);
        let expected = db.replay(db.beginning().unwrap(), 4).unwrap();
        let target = address(&mut db, 2);
        let others = [address(&mut db, 1), address(&mut db, 3)];
        let old = db.work();
        let moved = db.relocate(2, Placement::Online, Encoding::Framed).unwrap();
        let new = db.work();
        assert_eq!(new.retired_files - old.retired_files, 2);
        assert_eq!(
            new.retired_bytes - old.retired_bytes,
            2 * target.info.bytes_per_copy
        );
        assert_eq!(
            new.pack_write_bytes - old.pack_write_bytes,
            2 * moved.bytes_per_copy
        );
        assert_eq!(new.switches - old.switches, 1);
        for addr in others.iter().chain([&target]) {
            for pin in [&addr.primary, &addr.replica] {
                assert_eq!(pin.path(&db.disk.layout).exists(), addr != &target);
            }
        }
        drop(db);
        let mut db = Engine::open(&root).unwrap();
        db.disk.skein = policy;
        assert_eq!(db.verify_pack(2).unwrap(), moved);
        assert_eq!(db.replay(db.beginning().unwrap(), 4).unwrap(), expected);
        for pos in 1..=4 {
            assert_eq!(db.decision(pos).unwrap(), expected[pos as usize - 1]);
        }
    }
}

#[test]
fn three_physical_packs_still_have_one_commit_point() {
    for (stop, selected) in [
        ("partial", false),
        ("staged", false),
        ("selected", true),
        ("before-ack", true),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("exit");
        let (_, first) = crash::seed(&root, IndexLayout::Paired);
        crash::interrupt_as(&root, stop, "skein");
        let mut db = Engine::open(&root).unwrap();
        let info = db.info().unwrap();
        let expected = if selected { 4 } else { 1 };
        assert_eq!((info.decisions, info.packs), (expected, expected));
        assert_eq!(db.decision(1).unwrap(), first);
        for pos in 1..=expected {
            assert_eq!(db.verify_pack(pos).unwrap().decisions, 1);
        }
        for lane in ["hot", "replica"] {
            let objects = fs::read_dir(root.join(lane))
                .unwrap()
                .filter(|f| {
                    f.as_ref()
                        .unwrap()
                        .path()
                        .extension()
                        .is_some_and(|e| e == "bin")
                })
                .count();
            assert_eq!(objects as u64, expected);
        }
        assert!(!root.join("PENDING").exists());
    }
}
