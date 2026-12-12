//! Reopened history observations for docs/research/basis-protocol.md.

#[path = "history_basis/oracle.rs"]
mod oracle;

use std::path::Path;

use qoredb::{
    CommitRequest, Cut, Error, Mutation, Operation, Selector, Store, StoreOptions, Transaction,
};
use serde::Serialize;

const OPTIONS: StoreOptions = StoreOptions {
    cache_bytes: 1024 * 1024,
};

fn request(id: char) -> CommitRequest {
    let put = |key: &str, time, value: &str| Mutation {
        entity: key.into(),
        event_time: Some(time),
        operation: Operation::Put {
            payload: value.into(),
        },
    };
    let delete = |key: &str| Mutation {
        entity: key.into(),
        event_time: Some(20),
        operation: Operation::Delete {
            reason: "basis-x".into(),
        },
    };
    let mutations = match id {
        'S' => vec![put("L", 0, "L"), put("R", 0, "R")],
        'A' => vec![put("L", 30, "A")],
        'B' => vec![put("L", 10, "B")],
        'C' => vec![put("R", 30, "C")],
        'D' => vec![put("R", 10, "D")],
        'X' => vec![delete("L"), delete("R")],
        _ => unreachable!(),
    };
    CommitRequest {
        request_id: id.to_string(),
        mutations,
    }
}

#[derive(Debug, Serialize)]
struct Observed {
    word: String,
    members: String,
    left: String,
    right: String,
    left_slots: u32,
    right_slots: u32,
    heads: String,
}

fn observe(store: &Store, end: Cut, feed: &[Transaction]) -> Observed {
    let mut ids: Vec<_> = feed[1..].iter().map(|tx| tx.request_id.as_str()).collect();
    let word = ids.concat();
    ids.sort_unstable();
    ids.dedup();
    let members = ids.concat();
    let route = |entity: &str| {
        let mut lane = String::new();
        let mut slots = 0;
        for (i, tx) in feed[1..].iter().enumerate() {
            if tx.events.iter().any(|v| v.entity == entity) {
                lane.push_str(&tx.request_id);
                slots |= 1 << i;
            }
        }
        (lane, slots)
    };
    let (left, left_slots) = route("L");
    let (right, right_slots) = route("R");
    let mut heads = String::new();
    for key in ["L", "R"] {
        let latest = store.point(end, key, Selector::Latest).unwrap().unwrap();
        let tx = &feed[latest.id.transaction as usize - 1];
        assert_eq!(tx.events[latest.id.ordinal as usize], latest);
        heads.push_str(&tx.request_id);
    }
    Observed {
        word,
        members,
        left,
        right,
        left_slots,
        right_slots,
        heads,
    }
}

fn replay_word(dir: &Path, word: &str) -> Observed {
    let mut store = Store::create(dir, OPTIONS).unwrap();
    let identity = store.info().unwrap().store_id;
    let mut receipts = Vec::new();
    let mut before_delete = None;
    let prefix = word.split_once('X').unwrap().0;
    for (i, id) in std::iter::once('S').chain(word.chars()).enumerate() {
        if id == 'X' {
            let cut = store.pin(None).unwrap();
            before_delete = Some((cut, oracle::check(&store, cut, prefix)));
        }
        let intent = request(id);
        let receipt = store.commit(&intent).unwrap();
        assert_eq!(receipt.store_id, identity);
        assert_eq!(receipt.sequence, i as u64 + 1);
        assert_eq!(receipt.events as usize, intent.mutations.len());
        receipts.push((intent, receipt));
    }
    let (pinned, old) = before_delete.unwrap();
    let end = store.pin(None).unwrap();
    let info = store.info().unwrap();
    assert_eq!(info.head, word.len() as u64 + 1);
    assert_eq!(info.events, word.len() as u64 + 3);
    let feed = oracle::check(&store, end, word);
    assert_eq!(oracle::check(&store, pinned, prefix), old);
    drop(store);

    let mut store = Store::open(dir, OPTIONS).unwrap();
    assert_eq!(store.info().unwrap(), info);
    let reopened = oracle::check(&store, end, word);
    assert_eq!(reopened, feed);
    for (intent, receipt) in receipts {
        assert_eq!(store.commit(&intent).unwrap(), receipt);
    }
    let mut reversed = request('X');
    reversed.mutations.reverse();
    let mut changed = request('A');
    changed.request_id = "X".into();
    let mut mismatches = vec![reversed, changed];
    if let Some(id) = word.chars().find(|&id| id != 'X') {
        let mut wrong_key = request(id);
        let key = &mut wrong_key.mutations[0].entity;
        *key = if key == "L" { "R" } else { "L" }.into();
        mismatches.push(wrong_key);
    }
    for invalid in mismatches {
        assert!(matches!(
            store.commit(&invalid),
            Err(Error::RequestConflict)
        ));
    }
    assert_eq!(store.info().unwrap(), info);
    assert_eq!(oracle::check(&store, pinned, prefix), old);
    assert_eq!(oracle::check(&store, end, word), reopened);
    observe(&store, end, &reopened)
}

#[test]
fn reopened_history_basis() {
    let words = oracle::words();
    assert_eq!(words.len(), 261);
    for (n, count) in [(1, 1), (2, 8), (3, 36), (4, 96), (5, 120)] {
        assert_eq!(words.iter().filter(|s| s.len() == n).count(), count);
    }
    for word in words {
        let tmp = tempfile::tempdir().unwrap();
        let evidence = replay_word(&tmp.path().join("store"), &word);
        assert_eq!(evidence.word, word);
        println!("basis-word {}", serde_json::to_string(&evidence).unwrap());
    }
}
