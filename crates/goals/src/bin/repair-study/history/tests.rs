//! Unit evidence for the repair-018 history component.
use super::*;
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

fn cold() -> Vec<Vec<u8>> {
    (0..EXTENTS).map(extent).collect()
}

fn run_through(dir: &Path, cold: &[Vec<u8>], upto: usize) -> Value {
    let mut last = Value::Null;
    for index in 0..=upto {
        last = step(dir, cold, index).expect("step");
    }
    last
}

#[test]
fn extents_are_deterministic_and_exercise_every_packet() {
    let a = extent(0);
    let b = extent(0);
    assert_eq!(a, b);
    assert_eq!(a.len(), 163840);
    for packet in 0..PACKETS {
        let start = packet * PACKET_BYTES + HEADER_BYTES;
        let payload = &a[start..start + PACKET_BYTES - HEADER_BYTES];
        let body_len =
            u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
        let opaque = &payload[4 + body_len..];
        assert!(opaque.iter().all(|byte| *byte != 0));
        let unique: std::collections::BTreeSet<u8> = opaque.iter().copied().collect();
        assert!(
            unique.len() > 200,
            "packet {packet} unique {}",
            unique.len()
        );
    }
    for index in 0..EXTENTS {
        assert_ne!(extent(index), extent((index + 1) % EXTENTS));
    }
    validate(&cold()).expect("full cold validates");
}

#[test]
fn resume_after_stop_and_finish_match_cold_replacement() {
    let dir = TempDir::new().unwrap();
    let cold = cold();
    create(dir.path(), &cold).unwrap();
    run_through(dir.path(), &cold, 4);
    // The next call has no in-memory state; only the directory survives.
    let tail = run_through(dir.path(), &cold, 11);
    assert_eq!(tail["through"], 70);
    let fin = finish(dir.path(), &cold).expect("finish");
    assert_eq!(fin["through"], 70);
    assert_eq!(fin["attempts"], 72);
    assert_eq!(fin["replacement_matches"], true);
    assert_eq!(fin["tail"]["entries"], 12);
    assert_eq!(fin["tail"]["last_index"], 11);
    assert_eq!(fin["feed"]["cursor"], 70);
    assert_eq!(fin["policy"]["epoch"], 1);
    assert_eq!(fin["policy"]["withdrawn_keys"], serde_json::json!([4, 7]));
    assert_eq!(fin["policy"]["physical_purge"], false);
    assert_eq!(fin["fork"]["intents"], 10);
    assert_eq!(
        fin["commitment"], fin["oracle_commitment"],
        "replacement and live service agree"
    );
}

#[test]
fn exact_retry_is_ordered_and_writes_nothing() {
    let dir = TempDir::new().unwrap();
    let cold = cold();
    create(dir.path(), &cold).unwrap();
    run_through(dir.path(), &cold, 2);
    let path = dir.path().join("live-a/tail.jsonl");
    let before = fs::metadata(&path).unwrap().len();
    let first = step(dir.path(), &cold, 2).unwrap();
    let retry = step(dir.path(), &cold, 2).expect("retry");
    assert_eq!(retry["applied"], false);
    assert_eq!(retry["replayed"], true);
    assert_eq!(retry["commitment"], first["commitment"]);
    assert_eq!(retry["counters"]["journal_bytes"], 0);
    assert_eq!(retry["counters"]["journal_syncs"], 0);
    assert_eq!(retry["tail"]["entries"], first["tail"]["entries"]);
    assert_eq!(fs::metadata(&path).unwrap().len(), before);
    let gap = step(dir.path(), &cold, 4).unwrap_err();
    assert!(gap.contains("out-of-order"), "{gap}");
}

#[test]
fn fork_stays_private_and_withdrawal_blocks_stale_reads() {
    let dir = TempDir::new().unwrap();
    let cold = cold();
    create(dir.path(), &cold).unwrap();
    let out = run_through(dir.path(), &cold, 9);
    assert_eq!(out["policy"]["epoch"], 1);
    assert_eq!(out["fork"]["pin"], 6);
    let (specs, _) = extent::validate_prefix(&cold, EXTENTS - 1).unwrap();
    let loaded = load(dir.path(), base(&specs).unwrap(), &mut Counters::default()).unwrap();
    assert!(
        loaded
            .state
            .receipts
            .keys()
            .all(|id| *id < fixture::PRIVATE_BASE)
    );
    assert!(
        loaded
            .state
            .positions
            .iter()
            .all(|row| row.id < fixture::PRIVATE_BASE)
    );
    assert!(loaded.state.point(0, loaded.state.through, 4).is_err());
    assert_eq!(
        loaded.state.point(1, loaded.state.through, 4).unwrap(),
        model::Point::Withdrawn
    );
    let stale = loaded.state.prefix(27).unwrap();
    assert!(loaded.state.adopt(&stale).is_err());
    let private = loaded.state.child(6, &fixture::private_intents()).unwrap();
    assert!(
        private
            .receipts
            .keys()
            .any(|id| *id >= fixture::PRIVATE_BASE)
    );
    assert_ne!(private.commitment(), loaded.state.commitment());
}

#[test]
fn missing_or_divergent_live_copy_is_refused() {
    let dir = TempDir::new().unwrap();
    let cold = cold();
    create(dir.path(), &cold).unwrap();
    step(dir.path(), &cold, 0).unwrap();
    fs::remove_file(dir.path().join("live-b/tail.jsonl")).unwrap();
    let error = step(dir.path(), &cold, 1).unwrap_err();
    assert!(error.contains("live-b/tail.jsonl"), "{error}");
}

#[test]
fn corrupt_replacement_is_refused_without_credit() {
    let dir = TempDir::new().unwrap();
    let mut cold = cold();
    create(dir.path(), &cold).unwrap();
    step(dir.path(), &cold, 0).unwrap();
    let path = dir.path().join("live-a/tail.jsonl");
    let before = fs::metadata(&path).unwrap().len();
    cold[1][8 * PACKET_BYTES - 1] ^= 0x7f;
    let error = step(dir.path(), &cold, 1).unwrap_err();
    assert!(
        error.contains("digest") || error.contains("opaque"),
        "{error}"
    );
    assert_eq!(fs::metadata(&path).unwrap().len(), before);
    let valid = self::cold();
    let out = step(dir.path(), &valid, 1).unwrap();
    assert_eq!(out["through"], 42);
}

#[test]
fn hot_checkpoint_cannot_supply_cold_facts_or_future_actions() {
    let cold = cold();
    let (specs, _) = extent::validate_prefix(&cold, EXTENTS - 1).unwrap();
    let base = base(&specs).unwrap();
    for a in 0..ACTIONS {
        for t in fixture::action(a) {
            assert!(!base.receipts.contains_key(&t.id));
        }
    }
    let dir = TempDir::new().unwrap();
    create(dir.path(), &cold).unwrap();
    run_through(dir.path(), &cold, 1);
    let bytes = fs::read(dir.path().join("live-a/checkpoint.json")).unwrap();
    let cp: Checkpoint = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(cp.state.positions.len(), 6);
    assert!(cp.state.positions.iter().all(|p| p.position > 36));
    assert!(
        cp.state
            .versions
            .values()
            .flatten()
            .all(|p| p.position > 36)
    );
    assert!(
        cp.state
            .postings
            .values()
            .flatten()
            .all(|p| p.position > 36)
    );
    assert_eq!(cp.state.feed.last().unwrap().events.len(), 2);
    assert!(cp.state.clone().attach(cp.state).is_err());
}

#[test]
fn resealed_records_cannot_hide_extra_postings_or_intents() {
    let mut data = cold();
    let reference = data[0].clone();
    for record in [true, false] {
        data[0] = extent::rebuild(&reference, |p| {
            if record {
                p[3].records = p[0].records.clone();
            } else {
                p[0].postings = p[3].postings.clone();
            }
        })
        .unwrap();
        let error = validate(&data).unwrap_err();
        assert!(error.contains("packet role payload"), "{error}");
    }
}

#[test]
fn controls_execute_real_negative_experiments() {
    let cold = cold();
    let out = controls(&cold).expect("controls");
    assert_eq!(out["passed"], out["total"]);
    assert!(out["total"].as_u64().unwrap() >= 15);
    assert_eq!(out["physical_purge"], false);
    let names: Vec<_> = out["experiments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap().to_string())
        .collect();
    assert!(names.contains(&"fresh_hash_wrong_posting_coverage".to_string()));
    assert!(names.contains(&"stale_restore_cannot_reverse_withdrawal".to_string()));
    assert!(names.contains(&"prefix_hole".to_string()));
}
