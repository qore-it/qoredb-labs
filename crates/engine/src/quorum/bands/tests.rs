use super::*;
use crate::handoff::Pin;
use crate::handoff::branches::{Action, Edit, Request, View, Write};
use std::path::PathBuf;

fn dir(name: &str) -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join(name);
    // The cluster initializer creates the member and its data directory first.
    std::fs::create_dir_all(root.join("data")).expect("member root");
    (tmp, root)
}

fn genesis() -> Head {
    Head {
        slot: 0,
        digest: digest("bands/genesis"),
        policy: 0,
    }
}

fn view() -> View {
    View {
        branch: 0,
        policy: 0,
        cut: Pin {
            domain: StoreId([3; 16]),
            epoch: 0,
            group: 0,
            through: 0,
            checkpoint: 0,
            commitment: digest("bands/cut"),
        },
    }
}

fn command(id: u64) -> Command {
    Command {
        actor: 0,
        request: Request {
            id,
            base: view(),
            action: Action::Update(vec![Write {
                key: 1,
                time: 7,
                edit: Edit::Put(id.to_string()),
            }]),
        },
    }
}

fn batch(prior: &Head, ids: impl IntoIterator<Item = u64>) -> Vec<(Head, Stored)> {
    let mut prior = prior.clone();
    let mut entries = Vec::new();
    for id in ids {
        let command = command(id);
        let next = prior.advance(&command).expect("next head");
        entries.push((
            next.clone(),
            Stored::Complete {
                prior: prior.clone(),
                command,
            },
        ));
        prior = next;
    }
    entries
}

fn stored(entry: &(Head, Stored)) -> (&Head, &Command) {
    let Stored::Complete { prior, command } = &entry.1 else {
        panic!("bands carry only complete commands")
    };
    (prior, command)
}

#[test]
fn a_preseal_restart_hides_and_then_reuses_the_unsealed_tail() {
    let (_tmp, root) = dir("preseal");
    let empty = Bands::create(&root).expect("create");
    assert_eq!(empty.through, 0);
    let mut bands = Bands::open(&root, &empty).expect("open");
    let head = batch(&genesis(), 1..=2);
    let sealed = bands.stage(&empty, &head).expect("stage sealed prefix");
    assert_eq!(sealed.through, 2);
    let tail = batch(&head[1].0, 3..=4);
    let ahead = bands.stage(&sealed, &tail).expect("stage unsealed tail");
    assert_eq!(ahead.through, 4);
    drop(bands);

    // The ordered seal still names slot 2, so the durable tail is invisible.
    let mut bands = Bands::open(&root, &sealed).expect("reopen at the old seal");
    assert!(matches!(
        bands.read(&sealed, &tail[0].0),
        Err(Failure::Stale)
    ));
    let bytes = bands.frames().expect("frames");
    let retried = bands.stage(&sealed, &tail).expect("identical retry");
    assert_eq!(retried, ahead);
    assert_eq!(bands.frames().expect("frames"), bytes);
    let (prior, applied) = match bands.read(&retried, &tail[1].0).expect("read tail") {
        Stored::Complete { prior, command } => (prior, command),
        _ => panic!("wrong arm"),
    };
    assert_eq!(&prior, stored(&tail[1]).0);
    assert_eq!(&applied, stored(&tail[1]).1);
}

#[test]
fn a_shorter_retry_does_not_seal_the_other_lanes_unpublished_rows() {
    let (_dir, root) = dir("shorter");
    let original = Bands::create(&root).unwrap();
    let mut db = Bands::open(&root, &original).unwrap();
    let entries = batch(&genesis(), 1..=4);
    db.stage(&original, &entries).unwrap();
    let short = db.stage(&original, &entries[..1]).unwrap();
    assert_eq!(short.lanes[0].height, 0);
    drop(db);
    let mut db = Bands::open(&root, &short).unwrap();
    let prior_bytes = db.frames().unwrap();
    for e in &entries[1..] {
        assert!(matches!(db.read(&short, &e.0), Err(Failure::Stale)));
    }
    let full = db.stage(&short, &entries[1..]).unwrap();
    assert_eq!(full.through, 4);
    assert_eq!(db.frames().unwrap(), prior_bytes);
}

#[test]
fn a_rebatched_prefix_is_idempotent_but_a_changed_value_is_refused() {
    let (_tmp, root) = dir("rebatch");
    let empty = Bands::create(&root).expect("create");
    let mut bands = Bands::open(&root, &empty).expect("open");
    let all = batch(&genesis(), 1..=4);
    let first = bands.stage(&empty, &all[..2]).expect("duplicate prefix");
    assert_eq!(bands.stage(&empty, &all[..2]).expect("retry"), first);

    // Mixed: the certified prefix is durable, the rest of the batch is new.
    let mixed = bands.stage(&empty, &all).expect("mixed rebatch");
    assert_eq!(mixed.through, 4);
    assert_eq!(bands.stage(&empty, &all).expect("full retry"), mixed);

    let bytes = bands.frames().expect("frames");
    let other = batch(&genesis(), [99, 2, 3, 4]);
    assert!(matches!(bands.stage(&empty, &other), Err(Failure::Invalid)));
    assert_eq!(bands.frames().expect("frames"), bytes);
    let (prior, applied) = match bands.read(&mixed, &all[0].0).expect("original row") {
        Stored::Complete { prior, command } => (prior, command),
        _ => panic!("wrong arm"),
    };
    assert_eq!(&prior, stored(&all[0]).0);
    assert_eq!(applied.request.id, 1);
}

#[test]
fn each_lane_is_written_and_verified_independently() {
    let (_tmp, root) = dir("lanes");
    let empty = Bands::create(&root).expect("create");
    let ids = [empty.lanes[0].id, empty.lanes[1].id];
    assert_ne!(ids[0], ids[1]);
    let mut bands = Bands::open(&root, &empty).expect("open");
    let four = batch(&genesis(), 1..=4);
    let seal = bands.stage(&empty, &four).expect("stage two lanes");
    // Slots 2 and 4 landed in x, slots 1 and 3 in y, one commit each.
    assert_eq!(bands.lanes[0].info().unwrap().head, 1);
    assert_eq!(bands.lanes[1].info().unwrap().head, 1);
    assert_eq!(bands.lanes[0].info().unwrap().store_id, ids[0]);
    let bytes = bands.frames().expect("frames");
    assert!(bytes > 0);
    assert_eq!(
        bytes,
        bands.lanes[0].info().unwrap().stored_frame_bytes
            + bands.lanes[1].info().unwrap().stored_frame_bytes
    );

    // A single command commits only its own lane.
    let one = batch(&four[3].0, 5..=5);
    let seal = bands.stage(&seal, &one).expect("stage one lane");
    assert_eq!(bands.lanes[0].info().unwrap().head, 1);
    assert_eq!(bands.lanes[1].info().unwrap().head, 2);
    let three = batch(&one[0].0, 6..=8);
    let seal = bands.stage(&seal, &three).expect("stage uneven lanes");
    assert_eq!(bands.lanes[0].info().unwrap().head, 2);
    assert_eq!(bands.lanes[1].info().unwrap().head, 3);
    drop(bands);

    let bands = Bands::open(&root, &seal).expect("reopen");
    for entry in four.iter().chain(&one).chain(&three) {
        let (prior, applied) = match bands.read(&seal, &entry.0).expect("sealed read") {
            Stored::Complete { prior, command } => (prior, command),
            _ => panic!("wrong arm"),
        };
        assert_eq!(&prior, stored(entry).0);
        assert_eq!(&applied, stored(entry).1);
    }
}

#[test]
fn reads_require_the_sealed_slot_and_digest() {
    let (_tmp, root) = dir("reads");
    let empty = Bands::create(&root).expect("create");
    let mut bands = Bands::open(&root, &empty).expect("open");
    let four = batch(&genesis(), 1..=4);
    let seal = bands.stage(&empty, &four).expect("stage");

    assert!(matches!(
        bands.read(&seal, &genesis()),
        Err(Failure::Invalid)
    ));
    let late = batch(&four[3].0, 5..=5);
    assert!(matches!(bands.read(&seal, &late[0].0), Err(Failure::Stale)));
    let mut forked = four[1].0.clone();
    forked.digest = digest("bands/fork");
    assert!(matches!(bands.read(&seal, &forked), Err(Failure::Corrupt)));
    let mut ahead = seal.clone();
    ahead.through += 1;
    assert!(matches!(
        bands.read(&ahead, &late[0].0),
        Err(Failure::Corrupt)
    ));
    assert!(matches!(
        bands.read(&empty, &four[0].0),
        Err(Failure::Stale)
    ));
}

#[test]
fn a_substituted_or_missing_lane_fails_closed() {
    let (_tmp, root) = dir("volumes");
    let empty = Bands::create(&root).expect("create");
    let mut bands = Bands::open(&root, &empty).expect("open");
    let four = batch(&genesis(), 1..=4);
    let seal = bands.stage(&empty, &four).expect("stage");
    drop(bands);

    let x = root.join("data/x");
    std::fs::rename(&x, root.join("data/old")).expect("retire lane x");
    let options = crate::quorum::storage::OPTIONS;
    let fresh = Store::create_with_recovery(&x, options, RecoveryMode::AllocatorSnapshot)
        .expect("substitute lane x");
    drop(fresh);
    assert!(matches!(Bands::open(&root, &seal), Err(Failure::Corrupt)));

    std::fs::remove_dir_all(root.join("data/y")).expect("lose lane y");
    assert!(matches!(
        Bands::open(&root, &seal),
        Err(Failure::Unavailable)
    ));
    // An empty seal cannot be adopted by the substituted pair either.
    assert!(matches!(
        Bands::open(&root, &empty),
        Err(Failure::Unavailable)
    ));
}
