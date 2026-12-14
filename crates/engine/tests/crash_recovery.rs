use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::Command;

use qoredb::{
    CommitRequest, CompressionPolicy, Error, Mutation, Operation, PageLimits, RecoveryMode,
    SearchOptions, SearchPath, Selector, Store, StoreOptions,
};

struct AbortDuringStaging;

impl CompressionPolicy for AbortDuringStaging {
    fn try_compress(&self, _: &[u8]) -> bool {
        std::process::abort()
    }
}

fn transaction(id: &str, prefix: &str) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: (0..3)
            .map(|slot| Mutation {
                entity: format!("{prefix}-{slot}"),
                event_time: Some(slot),
                operation: Operation::Put {
                    payload: format!("{prefix}-{slot}:{}", "abc".repeat(1024)),
                },
            })
            .collect(),
    }
}

fn child(root: &Path, crash: &str) -> ! {
    let mut db = Store::open(root, StoreOptions::default()).unwrap();
    match crash {
        "staging" | "staging-with-fresh-prefix" => {
            if crash == "staging-with-fresh-prefix" {
                db.commit(&transaction("extra-prefix", "extra")).unwrap();
            }
            db.commit_with_policy(&transaction("second", "other"), &AbortDuringStaging)
                .unwrap();
            panic!("abort did not happen before commit");
        }
        "after-commit" => {
            db.commit(&transaction("second", "other")).unwrap();
            std::process::abort();
        }
        _ => panic!("unrecognized crash mode"),
    }
}

fn case(mode: RecoveryMode, crash: &str, indexed: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("db");
    let opts = StoreOptions::default();
    let mut db = Store::create_with_recovery(&root, opts, mode).unwrap();
    if indexed {
        db.index_text(None).unwrap();
    }
    let first = transaction("first", "original");
    let receipt = db.commit(&first).unwrap();
    drop(db);
    let (clean, open) = Store::open_observed(&root, opts).unwrap();
    assert_eq!(
        open.full_repair_callbacks, 0,
        "closed database should not need a scan"
    );
    drop(clean);
    drop(Store::open_without_full_repair(&root, opts).unwrap());
    let outcome = Command::new(std::env::current_exe().unwrap())
        .arg("--child")
        .arg(&root)
        .arg(crash)
        .status()
        .unwrap();
    assert_eq!(outcome.signal(), Some(6), "{mode:?} {crash}: {outcome:?}");
    let full_repair_expected = mode == RecoveryMode::Scan && crash != "staging";
    if full_repair_expected {
        assert!(matches!(
            Store::open_without_full_repair(&root, opts),
            Err(Error::FullRepairRequired)
        ));
    }
    let (mut db, open) = Store::open_observed(&root, opts).unwrap();
    assert_eq!(
        open.full_repair_callbacks > 0,
        full_repair_expected,
        "{mode:?} {crash}: {open:?}"
    );
    let info = db.info().unwrap();
    assert_eq!(info.recovery_mode, mode);
    let prefix = if crash == "staging-with-fresh-prefix" {
        2
    } else {
        1
    };
    assert_eq!(info.head, prefix + u64::from(crash == "after-commit"));
    let cut = db.pin(None).unwrap();
    if indexed {
        let page = db.search(cut, "other", &SearchOptions::default()).unwrap();
        assert_eq!(page.path, SearchPath::Index);
        assert_eq!(page.total_hits, if crash == "after-commit" { 3 } else { 0 });
        assert_eq!(db.text_progress().unwrap().unwrap().through, cut.sequence);
    }
    for index in 0..3 {
        let found = db
            .point(cut, &format!("other-{index}"), Selector::Latest)
            .unwrap();
        assert_eq!(found.is_some(), crash == "after-commit");
    }
    assert_eq!(db.commit(&first).unwrap(), receipt);
    let second = transaction("second", "other");
    let recovered = db.commit(&second).unwrap();
    assert_eq!(recovered.sequence, prefix + 1);
    assert_eq!(db.commit(&second).unwrap(), recovered);
    if indexed {
        let cut = db.pin(None).unwrap();
        let page = db.search(cut, "other", &SearchOptions::default()).unwrap();
        assert_eq!(page.total_hits, 3);
        assert_eq!(page.path, SearchPath::Index);
        db.audit_page(cut, 0, PageLimits::default()).unwrap();
    }
    let feed = db
        .feed(db.pin(None).unwrap(), 0, PageLimits::default())
        .unwrap();
    assert_eq!(feed.items.len() as u64, prefix + 1);
    let last = feed.items.last().unwrap();
    assert_eq!(last.events.len(), 3);
    for (actual, expected) in last.events.iter().zip(second.mutations) {
        assert_eq!(actual.entity, expected.entity);
        assert_eq!(actual.operation, expected.operation);
    }
    println!("{mode:?} {crash} index={indexed}: process-abort and retry passed");
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--child")) {
        let root = args.next().unwrap();
        let crash = args.next().unwrap();
        child(Path::new(&root), crash.to_str().unwrap());
    }
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for crash in ["staging", "staging-with-fresh-prefix", "after-commit"] {
            case(mode, crash, false);
            case(mode, crash, true);
        }
    }
}
