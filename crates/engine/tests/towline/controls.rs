use std::fs;
use std::path::Path;

use qoredb::{
    CommitRequest, Condition, Store, StoreInfo, StoreOptions, TransactionRequest, TransactionStatus,
};

use super::fixture::{
    BaseBinding, Fixture, TerminalBinding, full_feed, intent_digest, put, sha256_hex,
};
use super::replay::{Refusal, replay_journal};
use super::wire::{DecisionRecord, decode_journal, encode_journal};

pub fn load_journal(fixture: &Fixture) -> (Vec<u8>, Vec<DecisionRecord>) {
    let bytes = fs::read(&fixture.journal_path).unwrap();
    let records = decode_journal(&bytes).unwrap();
    assert_eq!(encode_journal(&records), bytes, "journal round-trip");
    (bytes, records)
}

pub fn assert_inactive(parent: &Path, destination: &Path) {
    assert!(
        !destination.exists(),
        "destination was activated: {}",
        destination.display()
    );
    let name = destination.file_name().unwrap().to_string_lossy();
    let staging = parent.join(format!(".{name}.staging"));
    assert!(
        !staging.exists(),
        "staging was left behind: {}",
        staging.display()
    );
    let leftovers = fs::read_dir(parent)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("qoredb-restore") || name.ends_with(".staging"))
        .collect::<Vec<_>>();
    assert!(leftovers.is_empty(), "leftover staging: {leftovers:?}");
}

pub fn rehash(records: &[DecisionRecord], original: &TerminalBinding) -> TerminalBinding {
    let encoded = encode_journal(records);
    TerminalBinding {
        record_count: records.len(),
        encoded_bytes: encoded.len(),
        inventory_sha256: sha256_hex(&encoded),
        terminal_info: original.terminal_info,
        feed_sha256: original.feed_sha256.clone(),
    }
}

pub fn refuse(
    fixture: &Fixture,
    root: &Path,
    name: &str,
    records: &[DecisionRecord],
    base: &BaseBinding,
    terminal: &TerminalBinding,
    expected: Refusal,
) {
    let destination = root.join(name);
    let actual = replay_journal(
        &fixture.package,
        &fixture.package_report,
        &destination,
        records,
        base,
        terminal,
        None,
    )
    .unwrap_err();
    assert_eq!(actual, expected, "control {name}");
    assert_inactive(root, &destination);
}

pub fn foreign_record(root: &Path, fixture: &Fixture) -> DecisionRecord {
    let foreign_root = root.join("foreign-source");
    let mut store = Store::create(&foreign_root, StoreOptions::default()).unwrap();
    store
        .commit(&CommitRequest {
            request_id: "foreign-base".into(),
            mutations: vec![put("doc/a", "alpha", Some(1))],
        })
        .unwrap();
    let base = store.pin(None).unwrap();
    assert_ne!(base.store_id, fixture.base_binding.cut.store_id);
    let request = TransactionRequest {
        request_id: "foreign-decision".into(),
        conditions: vec![Condition::Absent {
            entity: "doc/q".into(),
        }],
        mutations: vec![put("doc/q", "foreign", Some(9))],
    };
    let intent = intent_digest(base, &request);
    let outcome = store.transact(base, &request).unwrap();
    assert_eq!(outcome.status, TransactionStatus::Committed);
    DecisionRecord {
        base,
        request,
        intent,
        outcome,
    }
}

pub fn check_restored(
    fixture: &Fixture,
    destination: &Path,
    records: &[DecisionRecord],
) -> StoreInfo {
    let mut store = Store::open(destination, StoreOptions::default()).unwrap();
    assert_eq!(store.info().unwrap(), fixture.source_info);
    assert_eq!(full_feed(&store), fixture.source_feed);
    for (id, expected) in fixture.source_ids.iter().zip(&fixture.source_outcomes) {
        assert_eq!(
            store.outcome(id).unwrap().as_ref(),
            expected.as_ref(),
            "registry {id}"
        );
    }
    let g5 = &records[4];
    let before_info = store.info().unwrap();
    let before_feed = full_feed(&store);
    let retried = store.transact(g5.base, &g5.request).unwrap();
    assert_eq!(retried, g5.outcome);
    assert_eq!(store.info().unwrap(), before_info);
    assert_eq!(full_feed(&store), before_feed);

    let g2 = &records[1];
    let retried_nonwrite = store.transact(g2.base, &g2.request).unwrap();
    assert_eq!(retried_nonwrite, g2.outcome);
    assert_eq!(retried_nonwrite.status, TransactionStatus::ReadOnly);
    assert_eq!(store.info().unwrap(), before_info);
    assert_eq!(full_feed(&store), before_feed);
    store.info().unwrap()
}
