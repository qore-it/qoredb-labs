use super::*;
use crate::partition::{Batch, Transfer};
use std::fs;

fn binding() -> (tempfile::TempDir, Arc<Database>) {
    let (temp, mut store) = super::super::tests::sample();
    Batch::prepare(&store, 2, 0)
        .unwrap()
        .unwrap()
        .install(&mut store)
        .unwrap();
    drop(store);
    let root = temp.path().join("db");
    let tier = temp.path().join("pool");
    for i in 0..8 {
        fs::create_dir_all(tier.join(format!("slot-{i}"))).unwrap();
    }
    let mut store = Store::open_code(&root, Default::default(), &tier).unwrap();
    Transfer::prepare(&store)
        .unwrap()
        .unwrap()
        .install(&mut store)
        .unwrap();
    drop(store);
    for i in 0..2 {
        fs::rename(
            tier.join(format!("slot-{i}")),
            temp.path().join(format!("offline-{i}")),
        )
        .unwrap();
    }
    for i in 2..4 {
        for file in fs::read_dir(tier.join(format!("slot-{i}"))).unwrap() {
            fs::remove_file(file.unwrap().path()).unwrap();
        }
    }
    let store = Store::open_code(root, Default::default(), &tier).unwrap();
    let mut db = Database::new(
        store,
        false,
        1,
        Default::default(),
        None,
        Some(TierOptions {
            paused: true,
            ..Default::default()
        }),
    )
    .unwrap();
    db.maintenance.enable_scrub(&db.reader, 1).unwrap();
    (temp, Arc::new(db))
}

#[test]
fn a_scrub_rebuilds_the_missing_piece_while_publication_is_occupied() {
    let (_temp, db) = binding();
    let writer = db.writer().unwrap();
    let before = writer.info().unwrap();
    let worker = start(&db).unwrap().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        let status = db.maintenance.code_scrub(&db.reader).unwrap();
        if status.phase == ScrubPhase::Waiting || db.stopping() || Instant::now() >= deadline {
            break status;
        }
        thread::sleep(Duration::from_millis(2));
    };
    db.stop();
    drop(writer);
    worker.join().unwrap().unwrap();
    assert_eq!(status.phase, ScrubPhase::Waiting);
    assert_eq!(
        status.work.members.iter().map(|m| m.created).sum::<u64>(),
        1
    );
    assert_eq!(status.verified_ranges, 0);
    assert_eq!(db.reader.info().unwrap(), before);
}

#[test]
fn even_matching_counts_cannot_join_two_different_inventories() {
    let (temp, db) = binding();
    let m = &db.maintenance;
    m.scrub_range(&db.reader).unwrap();
    let waiting = m.code_scrub(&db.reader).unwrap();
    assert_eq!(waiting.phase, ScrubPhase::Waiting);
    for i in 0..2 {
        fs::rename(
            temp.path().join(format!("offline-{i}")),
            temp.path().join(format!("pool/slot-{i}")),
        )
        .unwrap();
    }
    m.return_group(&db.reader, 0).unwrap();
    m.counters().scrub.as_mut().unwrap().first.as_mut().unwrap()[0] ^= 1;
    assert!(matches!(
        m.scrub_range(&db.reader),
        Err(Error::Corrupt(
            "return pass changed the coded object inventory"
        ))
    ));
    let status = m.code_scrub(&db.reader).unwrap();
    assert_eq!(
        (
            status.passes,
            status.verified_through,
            status.verified_ranges
        ),
        (0, 0, 0)
    );
    assert_eq!(status.work, waiting.work);
    assert_eq!(status.return_work, CodeScrubWork::default());
}
