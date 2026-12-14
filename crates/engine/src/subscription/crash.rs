use super::*;
use crate::{CommitRequest, Mutation, Operation, StoreOptions};
use std::cell::Cell;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::Command;

thread_local! {
    static ABORT: Cell<Option<bool>> = const {Cell::new(None)};
}

pub(super) fn reach(committed: bool) {
    if ABORT.get() == Some(committed) {
        std::process::abort();
    }
}

fn child(path: &Path, phase: &str, after: bool) -> ! {
    let mut db = Store::open(path.join("db"), StoreOptions::default()).unwrap();
    if phase == "processed" {
        use std::io::Write;
        let worker = db.subscriber("warehouse").unwrap();
        let page = worker.poll(PageLimits::default()).unwrap();
        let mut file = File::create_new(path.join("processed")).unwrap();
        file.write_all(&frame::canonical(&page).unwrap()).unwrap();
        file.sync_all().unwrap();
        std::process::abort();
    }
    ABORT.set(Some(after));
    if phase == "create" {
        db.subscribe("warehouse", 0).unwrap();
    } else {
        let worker = db.subscriber("warehouse").unwrap();
        let page = worker.poll(PageLimits::default()).unwrap();
        if phase == "ack" {
            worker.ack(page.token.as_ref().unwrap()).unwrap();
        }
    }
    panic!("checkpoint crash point was not reached");
}

#[test]
fn interrupted_consumer() {
    if let Some(path) = std::env::var_os("QOREDB_TEST_STREAM_DIR") {
        child(
            Path::new(&path),
            &std::env::var("QOREDB_TEST_STREAM_PHASE").unwrap(),
            std::env::var("QOREDB_TEST_STREAM_AFTER").unwrap() == "yes",
        );
    }
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for (phase, after) in [
            ("create", false),
            ("create", true),
            ("poll", false),
            ("poll", true),
            ("processed", false),
            ("ack", false),
            ("ack", true),
        ] {
            recover(mode, phase, after);
        }
    }
}

fn recover(mode: RecoveryMode, phase: &str, after: bool) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("db");
    let mut db = Store::create_with_recovery(&root, StoreOptions::default(), mode).unwrap();
    db.commit(&CommitRequest {
        request_id: "ship".into(),
        mutations: ["order", "parcel"]
            .map(|key| Mutation {
                entity: key.into(),
                event_time: None,
                operation: Operation::Put {
                    payload: "sent".into(),
                },
            })
            .into(),
    })
    .unwrap();
    let original = db.info().unwrap();
    if phase != "create" {
        db.subscribe("warehouse", 0).unwrap();
    }
    let before = if phase == "ack" {
        Some(
            db.subscriber("warehouse")
                .unwrap()
                .poll(PageLimits::default())
                .unwrap(),
        )
    } else {
        None
    };
    drop(db);
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "subscription::crash::interrupted_consumer"])
        .env("QOREDB_TEST_STREAM_DIR", dir.path())
        .env("QOREDB_TEST_STREAM_PHASE", phase)
        .env("QOREDB_TEST_STREAM_AFTER", if after { "yes" } else { "no" })
        .output()
        .unwrap();
    assert_eq!(
        output.status.signal(),
        Some(6),
        "{phase}/{mode:?} after={after}: {output:?}"
    );
    let mut db = Store::open(&root, StoreOptions::default()).unwrap();
    assert_eq!(db.info().unwrap(), original);
    if phase == "create" && !after {
        assert!(db.subscriber("warehouse").is_err());
        db.subscribe("warehouse", 0).unwrap();
    }
    let worker = db.subscriber("warehouse").unwrap();
    let status = worker.status().unwrap();
    let committed = phase == "ack" && after;
    let pending = phase == "processed" || (phase == "poll" && after) || (phase == "ack" && !after);
    assert_eq!(status.acknowledged, u64::from(committed));
    assert_eq!(status.pending_through, pending.then_some(1));
    let page = worker.poll(PageLimits::default()).unwrap();
    if phase == "processed" {
        assert_eq!(
            std::fs::read(dir.path().join("processed")).unwrap(),
            frame::canonical(&page).unwrap()
        );
    }
    if committed {
        assert!(page.items.is_empty() && page.token.is_none());
        worker.ack(&before.unwrap().token.unwrap()).unwrap();
    } else {
        if let Some(first) = before {
            assert_eq!(first, page);
        }
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].events.len(), 2);
        worker.ack(page.token.as_ref().unwrap()).unwrap();
    }
    assert_eq!(worker.status().unwrap().lag, 0);
    assert_eq!(db.info().unwrap(), original);
}
