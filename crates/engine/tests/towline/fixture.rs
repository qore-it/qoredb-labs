use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use qoredb::backup::{BackupOptions, Report, backup, restore, verify};
use qoredb::{
    CommitRequest, Condition, Conflict, Cut, Mutation, Operation, PageLimits, Store, StoreInfo,
    StoreOptions, Transaction, TransactionOutcome, TransactionRequest, TransactionStatus,
    VersionId,
};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::wire::{DecisionRecord, decode_journal, encode_journal};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BaseBinding {
    pub cut: Cut,
    pub info: StoreInfo,
    pub package_sha256: String,
    pub package_physical_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TerminalBinding {
    pub record_count: usize,
    pub encoded_bytes: usize,
    pub inventory_sha256: String,
    pub terminal_info: StoreInfo,
    pub feed_sha256: String,
}

pub struct Fixture {
    pub package: PathBuf,
    pub package_report: Report,
    pub journal_path: PathBuf,
    pub base_binding: BaseBinding,
    pub terminal: TerminalBinding,
    pub source_info: StoreInfo,
    pub source_feed: Vec<Transaction>,
    pub source_ids: Vec<String>,
    pub source_outcomes: Vec<Option<TransactionOutcome>>,
    pub source_retry_g2: TransactionOutcome,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(&mut text, "{byte:02x}").unwrap();
    }
    text
}

#[derive(Serialize)]
struct IntentInput<'a> {
    base: Cut,
    request: &'a TransactionRequest,
}

pub fn intent_digest(base: Cut, request: &TransactionRequest) -> String {
    sha256_hex(&serde_json::to_vec(&IntentInput { base, request }).unwrap())
}

pub fn feed_digest(feed: &[Transaction]) -> String {
    let mut bytes = Vec::new();
    for transaction in feed {
        bytes.extend_from_slice(&serde_json::to_vec(transaction).unwrap());
        bytes.push(b'\n');
    }
    sha256_hex(&bytes)
}

pub fn full_feed(store: &Store) -> Vec<Transaction> {
    let cut = store.pin(None).unwrap();
    let mut items = Vec::new();
    let mut after = 0;
    loop {
        let page = store.feed(cut, after, PageLimits::default()).unwrap();
        items.extend(page.items);
        match page.next {
            Some(next) => {
                assert!(next > after);
                after = next;
            }
            None => break,
        }
    }
    items
}

pub fn put(entity: &str, payload: &str, event_time: Option<i64>) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time,
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

fn delete(entity: &str, event_time: Option<i64>) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time,
        operation: Operation::Delete {
            reason: "removed".into(),
        },
    }
}

fn apply(
    store: &mut Store,
    base: Cut,
    request: TransactionRequest,
    records: &mut Vec<DecisionRecord>,
) -> TransactionOutcome {
    let intent = intent_digest(base, &request);
    let outcome = store.transact(base, &request).unwrap();
    records.push(DecisionRecord {
        base,
        request,
        intent,
        outcome: outcome.clone(),
    });
    outcome
}

pub fn build(root: &Path) -> Fixture {
    let source = root.join("source");
    let mut store = Store::create(&source, StoreOptions::default()).unwrap();
    store
        .commit(&CommitRequest {
            request_id: "base-seed".into(),
            mutations: vec![put("doc/a", "alpha", Some(1))],
        })
        .unwrap();
    let base_cut = store.pin(None).unwrap();
    let base_info = store.info().unwrap();
    drop(store);

    let package = root.join("base-package");
    let backup_report = backup(&source, &package, BackupOptions::default()).unwrap();
    let package_report = verify(&package, BackupOptions::default()).unwrap();
    assert_eq!(package_report, backup_report);
    assert_eq!(package_report.store, base_info);

    let mut store = Store::open(&source, StoreOptions::default()).unwrap();
    let mut records = Vec::new();

    let base = store.pin(None).unwrap();
    assert_eq!(base, base_cut);
    let outcome = apply(
        &mut store,
        base,
        TransactionRequest {
            request_id: "g1-multi".into(),
            conditions: vec![Condition::Absent {
                entity: "doc/b".into(),
            }],
            mutations: vec![
                put("doc/b", "beta", Some(2)),
                put("doc/c", "gamma", Some(2)),
            ],
        },
        &mut records,
    );
    assert_eq!(outcome.status, TransactionStatus::Committed);
    assert_eq!(outcome.sequence, Some(2));
    assert_eq!(outcome.events, 2);

    let base = store.pin(None).unwrap();
    assert_eq!(base.sequence, 2);
    let outcome = apply(
        &mut store,
        base,
        TransactionRequest {
            request_id: "g2-read-only".into(),
            conditions: vec![Condition::Head {}],
            mutations: Vec::new(),
        },
        &mut records,
    );
    assert_eq!(outcome.status, TransactionStatus::ReadOnly);
    assert_eq!(outcome.sequence, None);
    assert_eq!(outcome.events, 0);
    assert_eq!(outcome.checked_through, 2);

    let base = store.pin(None).unwrap();
    assert_eq!(base.sequence, 2);
    let outcome = apply(
        &mut store,
        base,
        TransactionRequest {
            request_id: "g3-conflict".into(),
            conditions: vec![Condition::Absent {
                entity: "doc/a".into(),
            }],
            mutations: vec![put("doc/x", "blocked", Some(3))],
        },
        &mut records,
    );
    assert_eq!(outcome.status, TransactionStatus::Conflict);
    assert_eq!(outcome.sequence, None);
    assert_eq!(outcome.events, 0);
    assert_eq!(outcome.conflict, Some(Conflict::Condition { index: 0 }));

    let base = store.pin(None).unwrap();
    assert_eq!(base.sequence, 2);
    let outcome = apply(
        &mut store,
        base,
        TransactionRequest {
            request_id: "g4-change".into(),
            conditions: vec![Condition::Version {
                entity: "doc/b".into(),
                version: VersionId {
                    transaction: 2,
                    ordinal: 0,
                },
            }],
            mutations: vec![delete("doc/a", Some(4))],
        },
        &mut records,
    );
    assert_eq!(outcome.status, TransactionStatus::Committed);
    assert_eq!(outcome.sequence, Some(3));
    assert_eq!(outcome.events, 1);

    let base = store.pin(None).unwrap();
    assert_eq!(base.sequence, 3);
    let lost = TransactionRequest {
        request_id: "g5-lost-reply".into(),
        conditions: vec![Condition::Unchanged {
            entity: "doc/c".into(),
        }],
        mutations: vec![put("doc/d", "delta", Some(5))],
    };
    let outcome = apply(&mut store, base, lost.clone(), &mut records);
    assert_eq!(outcome.status, TransactionStatus::Committed);
    assert_eq!(outcome.sequence, Some(4));
    assert_eq!(outcome.events, 1);
    let before_retry = store.info().unwrap();
    let retried = store.transact(base, &lost).unwrap();
    assert_eq!(retried, outcome);
    assert_eq!(store.info().unwrap(), before_retry);
    assert_eq!(store.outcome("g5-lost-reply").unwrap(), Some(outcome));

    let before_final = store.info().unwrap();
    assert_eq!(before_final.head, 4);
    let base = store.pin(None).unwrap();
    assert_eq!(base.sequence, 4);
    let outcome = apply(
        &mut store,
        base,
        TransactionRequest {
            request_id: "g6-final-nonwrite".into(),
            conditions: vec![Condition::Version {
                entity: "doc/d".into(),
                version: VersionId {
                    transaction: 4,
                    ordinal: 0,
                },
            }],
            mutations: Vec::new(),
        },
        &mut records,
    );
    assert_eq!(outcome.status, TransactionStatus::ReadOnly);
    assert_eq!(outcome.sequence, None);
    assert_eq!(outcome.events, 0);
    assert_eq!(outcome.checked_through, 4);
    assert_eq!(store.info().unwrap(), before_final);

    let g2 = records[1].clone();
    let source_retry_g2 = store.transact(g2.base, &g2.request).unwrap();
    assert_eq!(source_retry_g2, g2.outcome);
    assert_eq!(source_retry_g2.status, TransactionStatus::ReadOnly);

    let source_info = store.info().unwrap();
    let source_feed = full_feed(&store);
    let mut source_ids = vec!["base-seed".to_string()];
    source_ids.extend(records.iter().map(|r| r.request.request_id.clone()));
    let source_outcomes = source_ids
        .iter()
        .map(|id| store.outcome(id).unwrap())
        .collect::<Vec<_>>();
    assert!(source_outcomes[0].is_some());
    assert_eq!(source_outcomes[0].as_ref().unwrap().base, None);
    for (index, record) in records.iter().enumerate() {
        assert_eq!(source_outcomes[index + 1].as_ref(), Some(&record.outcome));
    }
    drop(store);

    let encoded = encode_journal(&records);
    let journal_path = root.join("journal.jsonl");
    fs::write(&journal_path, &encoded).unwrap();
    assert_eq!(
        decode_journal(&fs::read(&journal_path).unwrap()).unwrap(),
        records
    );
    let terminal = TerminalBinding {
        record_count: records.len(),
        encoded_bytes: encoded.len(),
        inventory_sha256: sha256_hex(&encoded),
        terminal_info: source_info,
        feed_sha256: feed_digest(&source_feed),
    };
    let base_binding = BaseBinding {
        cut: base_cut,
        info: base_info,
        package_sha256: package_report.sha256.clone(),
        package_physical_bytes: package_report.physical_bytes,
    };
    Fixture {
        package,
        package_report,
        journal_path,
        base_binding,
        terminal,
        source_info,
        source_feed,
        source_ids,
        source_outcomes,
        source_retry_g2,
    }
}

pub fn recover_events_only(
    fixture: &Fixture,
    destination: &Path,
    records: &[DecisionRecord],
) -> Store {
    let report = verify(&fixture.package, BackupOptions::default()).unwrap();
    assert_eq!(report, fixture.package_report);
    let restored = restore(&fixture.package, destination, BackupOptions::default()).unwrap();
    assert_eq!(restored.store, fixture.base_binding.info);
    let mut store = Store::open(destination, StoreOptions::default()).unwrap();
    assert_eq!(store.info().unwrap(), fixture.base_binding.info);
    assert_eq!(store.pin(None).unwrap(), fixture.base_binding.cut);
    for record in records
        .iter()
        .filter(|record| record.outcome.status == TransactionStatus::Committed)
    {
        let actual = store.transact(record.base, &record.request).unwrap();
        assert_eq!(
            actual, record.outcome,
            "event-only committed replay for {}",
            record.request.request_id
        );
    }
    store
}
