#[path = "watchpost/controls.rs"]
mod controls;
#[path = "watchpost/fixture.rs"]
mod fixture;
#[path = "watchpost/wire.rs"]
mod wire;
use controls::{
    Costs, event_only_control, interruption_cases, load_selection, load_snapshot, matrix,
    publish_rotation, refusal_controls, select_files, simultaneous_rollback, snapshot_path,
    witness_path,
};
use fixture::{MAX_UNRESOLVED, build, capacity_check};
use serde_json::json;
use std::fs;
use wire::sha256_hex;
const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/watchpost-protocol.md");
const PROTOCOL_SHA256: &str = "94adb426d2c45e2df424f9b5091e94fe30203b022a40a4612b5db99ef193607e";
const STRUCTURAL_SHA256: &str = "0fdd3651c7bd26a23d481db2df0d5d99f6626baaf507ff8f2bc903686f8a227e";
#[test]
fn watchpost_external_selection_and_joint_rollback_limit() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let fixture = build(root);
    assert!(fixture.equal_feed_same && fixture.equal_feed_diff_retry);
    assert!(fixture.equal_feed_diff_checkpoint && fixture.base_changed);
    let local = root.join("local");
    let witness = root.join("witness");
    fs::create_dir_all(&local).unwrap();
    fs::create_dir_all(&witness).unwrap();
    assert_ne!(local, witness);
    let mut normal = Costs::default();
    let mut previous = None;
    let mut rotations = 0usize;
    for snapshot in &fixture.snapshots {
        publish_rotation(&local, &witness, previous.as_ref(), snapshot, &mut normal);
        previous = Some(snapshot.selection());
        if snapshot.generation > 0 {
            rotations += 1;
        }
        assert_eq!(
            load_snapshot(&snapshot_path(&local, snapshot.generation)).unwrap(),
            *snapshot
        );
        assert_eq!(
            load_selection(&witness_path(&witness)).unwrap(),
            snapshot.selection()
        );
    }
    assert_eq!(rotations, 3);
    assert_eq!(
        select_files(&snapshot_path(&local, 3), &witness_path(&witness)),
        Ok(())
    );
    let mut stale_refusals = 0usize;
    for generation in 0..3 {
        assert_eq!(
            select_files(&snapshot_path(&local, generation), &witness_path(&witness)),
            Err("stale")
        );
        stale_refusals += 1;
    }
    let refusals = refusal_controls(root, &fixture);
    let matrix_summary = matrix(&fixture);
    assert_eq!(
        (matrix_summary.cases, matrix_summary.allowed_current),
        (36, 1)
    );
    assert_eq!(
        (
            matrix_summary.allowed_rollback_limit,
            matrix_summary.refused
        ),
        (1, 34)
    );
    let mut extra = Costs::default();
    let interrupt_cases = interruption_cases(
        root,
        &fixture.snapshots[2],
        &fixture.snapshots[3],
        &mut extra,
    );
    assert_eq!(interrupt_cases, 9);
    let rollback_accepted = simultaneous_rollback(
        root,
        &fixture.snapshots[1],
        &fixture.snapshots[2],
        &mut extra,
    );
    assert!(rollback_accepted);
    let (capacity_limit, capacity_refusals) = capacity_check(root);
    assert_eq!((capacity_limit, capacity_refusals), (MAX_UNRESOLVED, 1));
    let (local_accepts, event_accepts) = event_only_control(&fixture);
    assert_eq!((local_accepts, event_accepts), (3, 3));
    let outcomes = fixture.counts.writes
        + 1
        + fixture.counts.conflicts
        + fixture.counts.read_only
        + fixture.counts.acks;
    assert_eq!(outcomes, 11);
    let protocol_hash = sha256_hex(PROTOCOL);
    assert_eq!(protocol_hash, PROTOCOL_SHA256);
    let terminal = &fixture.snapshots[3];
    let structural = json!({
        "schema": "qoredb-labs/watchpost/v1", "protocol_sha256": protocol_hash,
        "synthetic": true, "hardware_timing": false, "qualification_evidence": false,
        "promotion": false, "deployment_authorized": false,
        "outcomes": outcomes, "writes": fixture.counts.writes + 1,
        "conflicts": fixture.counts.conflicts, "read_only": fixture.counts.read_only,
        "delivery_acks": fixture.counts.acks, "rotations": rotations,
        "generations": fixture.snapshots.len(), "base_changes": 1,
        "max_unresolved": fixture.counts.max_unresolved,
        "unresolved_limit": MAX_UNRESOLVED, "capacity_refusals": capacity_refusals,
        "retry_checks": fixture.counts.retry_checks,
        "store_reopen_checks": 1,
        "equal_feed_same": fixture.equal_feed_same,
        "equal_feed_diff_retry": fixture.equal_feed_diff_retry,
        "equal_feed_diff_checkpoint": fixture.equal_feed_diff_checkpoint,
        "equal_feed_local_accepts": refusals.local_accepts,
        "equal_feed_event_accepts": refusals.event_accepts,
        "equal_feed_exact_refuses": refusals.exact_refuses,
        "fabricated_outcome_local_accept": refusals.fabricated_local,
        "fabricated_outcome_exact_refuse": refusals.fabricated_exact,
        "refusal_controls": refusals.controls, "matrix_cases": matrix_summary.cases,
        "matrix_allowed_current": matrix_summary.allowed_current,
        "matrix_allowed_rollback_limit": matrix_summary.allowed_rollback_limit,
        "matrix_refused": matrix_summary.refused, "interrupt_cases": interrupt_cases,
        "stale_current_refusals": stale_refusals,
        "local_control_accepts": local_accepts, "event_only_accepts": event_accepts,
        "simultaneous_rollback_accepted": usize::from(rollback_accepted),
    });
    let structural_text = serde_json::to_string(&structural).unwrap();
    println!("\nQOREDB_WATCHPOST {structural_text}");
    let detail = json!({
        "schema": "qoredb-labs/watchpost/detail/v1", "protocol_sha256": protocol_hash,
        "normal_bytes": normal.bytes, "normal_file_syncs": normal.file_syncs,
        "normal_dir_syncs": normal.dir_syncs, "extra_bytes": extra.bytes,
        "extra_file_syncs": extra.file_syncs, "extra_dir_syncs": extra.dir_syncs,
        "total_extra_syncs": extra.file_syncs + extra.dir_syncs,
        "terminal_store_id": terminal.state.info.store_id.to_string(),
        "terminal_feed_sha256": terminal.state.feed_sha256,
        "current_contents_sha256": terminal.tip.contents_sha256,
        "current_snapshot_sha256": sha256_hex(&serde_json::to_vec(terminal).unwrap()),
    });
    println!(
        "QOREDB_WATCHPOST_DETAIL {}",
        serde_json::to_string(&detail).unwrap()
    );
    assert_eq!(sha256_hex(structural_text.as_bytes()), STRUCTURAL_SHA256);
}
