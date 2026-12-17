use std::path::Path;
use std::sync::atomic::Ordering;

use redb::ReadableDatabase;
use sha2::{Digest, Sha256};

use crate::schema::{ENTITIES, FRAMES, HISTORY, REQUESTS};
use crate::{
    CommitRequest, CompressionPolicy, Error, Mutation, Operation, RecoveryMode, Store, StoreOptions,
};

fn create(root: impl AsRef<Path>) -> Store {
    Store::create(root, StoreOptions::default()).expect("create store")
}

fn put(entity: &str, payload: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: None,
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

fn request(id: &str, mutations: Vec<Mutation>) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations,
    }
}

fn frame_bytes(store: &Store, sequence: u64) -> Vec<u8> {
    let read = store.db.begin_read().unwrap();
    let frames = read.open_table(FRAMES).unwrap();
    frames.get(sequence).unwrap().unwrap().value().to_vec()
}

fn replace_frame(store: &Store, sequence: u64, bytes: &[u8]) {
    let tx = store.begin_write().unwrap();
    {
        let mut frames = tx.open_table(FRAMES).unwrap();
        assert!(frames.insert(sequence, bytes).unwrap().is_some());
    }
    tx.commit().unwrap();
}

#[test]
fn write_path_witness_binds_the_actual_encoded_frame_and_replays() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = create(tmp.path().join("db"));
    let req = request(
        "one",
        vec![put("alpha", &"a".repeat(4096)), put("beta", "b")],
    );
    let (receipt, witness) = store.commit_witnessed(&req).unwrap();
    let stored = frame_bytes(&store, receipt.sequence);
    assert_eq!(receipt.sequence, 1);
    assert_eq!(receipt.events, 2);
    assert_eq!(witness.bytes(), stored.len() as u64);
    assert_eq!(
        witness.frame_digest.as_slice(),
        Sha256::digest(&stored).as_slice()
    );
    assert_eq!(witness.verify(&store).unwrap(), stored.len() as u64);
    assert_eq!(store.info().unwrap().head, 1);

    let (replayed, again) = store.commit_witnessed(&req).unwrap();
    assert_eq!(replayed, receipt);
    assert_eq!(again.bytes(), stored.len() as u64);
    assert_eq!(again.frame_digest, witness.frame_digest);
    assert_eq!(again.verify(&store).unwrap(), stored.len() as u64);
    assert_eq!(store.info().unwrap().head, 1, "replay must not write");
}

struct Never;

impl CompressionPolicy for Never {
    fn try_compress(&self, _: &[u8]) -> bool {
        false
    }
}

#[test]
fn replay_witness_hashes_the_actual_verified_stored_bytes() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = create(tmp.path().join("raw"));
    let req = request("raw", vec![put("alpha", &"x".repeat(4096))]);
    let receipt = store.commit_with_policy(&req, &Never).unwrap();
    let stored = frame_bytes(&store, receipt.sequence);

    let (replayed, witness) = store.commit_witnessed(&req).unwrap();
    assert_eq!(replayed, receipt);
    assert_eq!(witness.bytes(), stored.len() as u64);
    assert_eq!(
        witness.frame_digest.as_slice(),
        Sha256::digest(&stored).as_slice()
    );
    assert_eq!(witness.verify(&store).unwrap(), stored.len() as u64);

    let mut compressed = create(tmp.path().join("compressed"));
    let (_, fresh) = compressed.commit_witnessed(&req).unwrap();
    assert!(
        witness.bytes() > fresh.bytes(),
        "replay must bind the stored frame, not re-encode it"
    );
}

#[test]
fn later_unrelated_appends_are_allowed() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = create(tmp.path().join("db"));
    let first = request("one", vec![put("alpha", "a"), put("beta", "b")]);
    let (receipt, witness) = store.commit_witnessed(&first).unwrap();
    let length = witness.verify(&store).unwrap();
    assert_eq!(length, witness.bytes());

    store
        .commit(&request("later", vec![put("gamma", "c")]))
        .unwrap();
    assert_eq!(witness.verify(&store).unwrap(), length);

    let (replayed, replayed_witness) = store.commit_witnessed(&first).unwrap();
    assert_eq!(replayed, receipt);
    assert_eq!(replayed_witness.verify(&store).unwrap(), length);
    assert_eq!(store.info().unwrap().head, 2);
}

#[test]
fn replacing_the_witnessed_latest_version_refuses() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = create(tmp.path().join("db"));
    let (_, witness) = store
        .commit_witnessed(&request("one", vec![put("alpha", "v1")]))
        .unwrap();
    store
        .commit(&request("two", vec![put("alpha", "v2")]))
        .unwrap();
    assert!(matches!(
        witness.verify(&store),
        Err(Error::Corrupt(
            "frame witness: entity and history indexes disagree"
        ))
    ));
}

#[test]
fn replacing_the_frame_with_a_prior_version_refuses() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = create(tmp.path().join("db"));
    store
        .commit(&request("one", vec![put("alpha", &"a".repeat(26))]))
        .unwrap();
    let first = frame_bytes(&store, 1);
    let (receipt, witness) = store
        .commit_witnessed(&request("two", vec![put("alpha", "b")]))
        .unwrap();
    let second = frame_bytes(&store, receipt.sequence);
    assert_eq!(first.len(), second.len(), "replacement keeps the length");
    assert_ne!(first, second);
    replace_frame(&store, receipt.sequence, &first);
    assert!(matches!(witness.verify(&store), Err(Error::Corrupt(_))));
}

#[test]
fn same_length_damaged_frame_refuses_and_poisons() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = create(tmp.path().join("db"));
    let (receipt, witness) = store
        .commit_witnessed(&request("one", vec![put("alpha", "payload")]))
        .unwrap();
    let mut damaged = frame_bytes(&store, receipt.sequence);
    let length = damaged.len();
    damaged[length / 2] ^= 1;
    replace_frame(&store, receipt.sequence, &damaged);
    assert_eq!(frame_bytes(&store, receipt.sequence).len(), length);
    assert!(matches!(witness.verify(&store), Err(Error::Corrupt(_))));
    assert!(matches!(store.info(), Err(Error::NeedsRecovery)));
}

#[test]
fn missing_frame_or_index_entries_refuse() {
    for case in ["frames", "requests", "entities", "history"] {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = create(tmp.path().join("db"));
        let req = request("one", vec![put("alpha", "a")]);
        let (receipt, witness) = store.commit_witnessed(&req).unwrap();
        let tx = store.begin_write().unwrap();
        match case {
            "frames" => assert!(
                tx.open_table(FRAMES)
                    .unwrap()
                    .remove(receipt.sequence)
                    .unwrap()
                    .is_some()
            ),
            "requests" => assert!(
                tx.open_table(REQUESTS)
                    .unwrap()
                    .remove("one")
                    .unwrap()
                    .is_some()
            ),
            "entities" => assert!(
                tx.open_table(ENTITIES)
                    .unwrap()
                    .remove("alpha")
                    .unwrap()
                    .is_some()
            ),
            "history" => assert!(
                tx.open_table(HISTORY)
                    .unwrap()
                    .remove(("alpha", receipt.sequence))
                    .unwrap()
                    .is_some()
            ),
            _ => unreachable!(),
        }
        tx.commit().unwrap();
        assert!(witness.verify(&store).is_err(), "{case}");
    }
}

#[test]
fn foreign_store_refuses_without_poisoning() {
    let tmp = tempfile::tempdir().unwrap();
    let mut first = create(tmp.path().join("first"));
    let req = request("one", vec![put("alpha", "a")]);
    let (receipt, witness) = first.commit_witnessed(&req).unwrap();
    let mut second = create(tmp.path().join("second"));
    second.commit(&req).unwrap();
    assert_eq!(second.info().unwrap().head, receipt.sequence);
    assert!(matches!(
        witness.verify(&second),
        Err(Error::Invalid("frame witness belongs to another store"))
    ));
    assert!(second.info().is_ok(), "foreign ledger must not be poisoned");
    assert_eq!(witness.verify(&first).unwrap(), witness.bytes());
}

#[test]
fn invalid_and_conflicting_requests_do_not_issue_witnesses() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = create(tmp.path().join("db"));
    assert!(matches!(
        store.commit_witnessed(&request("bad", vec![])),
        Err(Error::Invalid("batch must contain 1..=256 mutations"))
    ));
    assert_eq!(store.info().unwrap().head, 0);

    let req = request("one", vec![put("alpha", "a")]);
    let (receipt, witness) = store.commit_witnessed(&req).unwrap();
    let conflict = request("one", vec![put("alpha", "b")]);
    assert!(matches!(
        store.commit_witnessed(&conflict),
        Err(Error::RequestConflict)
    ));
    assert_eq!(store.info().unwrap().head, receipt.sequence);
    assert_eq!(witness.verify(&store).unwrap(), witness.bytes());
}

#[test]
fn poisoned_storage_and_non_ordinary_stores_refuse() {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = create(tmp.path().join("poisoned"));
    let req = request("one", vec![put("alpha", "a")]);
    let (_, witness) = store.commit_witnessed(&req).unwrap();
    assert_eq!(witness.verify(&store).unwrap(), witness.bytes());
    store.poisoned.store(true, Ordering::Release);
    assert!(matches!(witness.verify(&store), Err(Error::NeedsRecovery)));
    assert!(matches!(
        store.commit_witnessed(&request("two", vec![put("beta", "b")])),
        Err(Error::NeedsRecovery)
    ));

    let mut two = crate::two_unit::create(
        tmp.path().join("two"),
        StoreOptions::default(),
        RecoveryMode::Scan,
    )
    .unwrap();
    assert!(matches!(
        two.commit_witnessed(&req),
        Err(Error::Unsupported(
            "frame witness requires an ordinary store"
        ))
    ));
    assert_eq!(two.info().unwrap().head, 0);

    let root = tmp.path().join("bound");
    {
        let _store = create(&root);
    }
    let tier = tmp.path().join("tier");
    std::fs::create_dir(&tier).unwrap();
    let mut bound = Store::open_bound(&root, StoreOptions::default(), Some(&tier)).unwrap();
    assert!(matches!(
        bound.commit_witnessed(&req),
        Err(Error::Unsupported(
            "frame witness requires an ordinary store"
        ))
    ));
    assert_eq!(bound.info().unwrap().head, 0);
}

struct PoisonOnCapture<'a>(&'a Store);

impl super::CommitObserver for PoisonOnCapture<'_> {
    type Output = crate::Receipt;

    fn observe_frame(&mut self, _: &[u8]) -> crate::Result<()> {
        self.0.poisoned.store(true, Ordering::Release);
        Ok(())
    }

    fn replay(
        &mut self,
        _: &redb::ReadTransaction,
        _: crate::StoreInfo,
        _: &CommitRequest,
        _: [u8; 32],
        _: &crate::Transaction,
        receipt: crate::Receipt,
    ) -> crate::Result<Self::Output> {
        Ok(receipt)
    }

    fn written(
        &mut self,
        _: &redb::WriteTransaction,
        _: crate::StoreInfo,
        _: &CommitRequest,
        _: [u8; 32],
        _: &crate::Transaction,
        receipt: crate::Receipt,
    ) -> crate::Result<Self::Output> {
        Ok(receipt)
    }
}

#[test]
fn poisoning_during_capture_blocks_publication_and_replayed_receipts() {
    for replay in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("observer");
        let mut db = create(&path);
        let req = request("test", vec![put("key", "value")]);
        if replay {
            db.commit(&req).unwrap();
        }
        let mut observer = PoisonOnCapture(&db);
        let result = db.commit_inner_with(
            &req,
            &crate::frame::RuleCompression,
            None,
            super::super::default_stage,
            &mut observer,
        );
        assert!(matches!(result, Err(Error::NeedsRecovery)));
        drop(db);
        let reopened = Store::open(&path, StoreOptions::default()).unwrap();
        assert_eq!(reopened.info().unwrap().head, u64::from(replay));
    }
}
