#![recursion_limit = "256"]
#[path = "lockgate/fixture.rs"]
mod fixture;
#[path = "lockgate/process.rs"]
mod process;
#[path = "lockgate/scenarios.rs"]
mod scenarios;
#[path = "lockgate/selection.rs"]
mod selection;
#[path = "lockgate/wire.rs"]
mod wire;

use fixture::MAX_INTERVENING;
use serde_json::json;
use wire::Costs;

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/lockgate-protocol.md");
const PROTOCOL_SHA256: &str = "df1c8c633e03ba341bf0dc00c4facc35309bfbee30ca39dad0395c22683f6ce7";
const STRUCTURAL_SHA256: &str = "e7dc8b1439442888a6981e80fe96eae243edbfe291a24120602413bd34eb73aa";

#[test]
#[ignore = "private Lockgate child, requires the parent test's spec"]
fn publisher_child() {
    process::child_main(&std::env::var(process::CHILD_ENV).unwrap());
}

#[test]
fn lockgate_external_selection_and_package_recovery() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::Builder::new()
        .prefix("qoredb-lockgate-")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap();
    let root = temp.path();
    let mut normal = Costs::default();
    let mut extra = Costs::default();
    let fixture = fixture::build(root, &mut normal);
    assert!(fixture.equal_feed);
    assert_eq!(fixture.intervening_decisions, 4);
    assert!(fixture.intervening_decisions <= MAX_INTERVENING);
    assert_eq!(fixture.info_a.head, fixture.info_b.head);
    assert_eq!(fixture.info_a.events, fixture.info_b.events);
    assert_eq!(fixture.info_a.store_id, fixture.info_b.store_id);
    assert_ne!(fixture.reports[0].sha256, fixture.reports[1].sha256);
    assert_ne!(fixture.outcomes_a, fixture.outcomes_b);
    assert_ne!(fixture.status_a, fixture.status_b);
    assert_ne!(fixture.delivery_a.token, fixture.delivery_b.token);

    let loss = scenarios::loss_and_recovery(root, &fixture, &mut normal);
    assert_eq!(
        (
            loss.decision_presence,
            loss.decision_absence,
            loss.retry_checks,
            loss.ack_behavior,
            loss.no_fallback
        ),
        (3, 2, 4, 1, 1)
    );
    assert_eq!((loss.restored_a, loss.restored_b), (1, 1));

    let refusals = selection::refusal_controls(root, &fixture, &mut extra);
    assert_eq!(refusals.controls, 15);
    assert_eq!(refusals.local_absent_accepts, 1);
    assert_eq!(refusals.recovery_refusals, 1);

    let interruption = scenarios::interruption_checks(root, &fixture, &mut extra);
    assert_eq!(interruption.stops, process::STOPS.len());
    assert_eq!(interruption.loss_restores, process::STOPS.len());
    assert_eq!(interruption.local_new_retained_old, 4);
    assert_eq!(interruption.synced_before_reply, 1);
    assert_eq!(interruption.reply_after, 1);
    assert_eq!(interruption.exposed_unselected_replies, 0);
    assert_eq!(interruption.local_ahead_precedes_selection, 1);
    assert_eq!(interruption.reopened_before_reply, 1);
    assert_eq!(interruption.reopened_after_reply, 1);
    assert_eq!(interruption.stale_refusals, 4);
    assert_eq!(interruption.future_refusals, 7);

    let pin = scenarios::pin_and_retire(root, &fixture, &mut extra);
    assert_eq!(pin.pin_blocks_retirement, 1);
    assert_eq!(pin.retire_before_replacement, 1);
    assert_eq!(pin.retire_after_release, 1);
    assert_eq!(pin.fresh_recovery_without_old, 1);
    assert_eq!(pin.premature_retirements, 0);

    let writer = scenarios::single_writer_exclusion(root, &fixture, &mut extra);
    assert_eq!(writer, 1);

    let (head_accepts, selected_accepts) = scenarios::equal_head_control(&fixture);
    assert_eq!((head_accepts, selected_accepts), (2, 1));
    let equal_head_ambiguous = head_accepts == 2 && selected_accepts == 1;

    let protocol_hash = wire::sha256_hex(PROTOCOL);
    assert_eq!(protocol_hash, PROTOCOL_SHA256);
    let structural = json!({
        "schema": "qoredb-labs/lockgate/v1",
        "protocol_sha256": protocol_hash,
        "synthetic": true,
        "hardware_timing": false,
        "promotion": false,
        "qualification_evidence": false,
        "deployment_authorized": false,
        "packages": 2,
        "generations": 2,
        "equal_head": fixture.info_a.head == fixture.info_b.head
            && fixture.info_a.events == fixture.info_b.events
            && fixture.info_a.store_id == fixture.info_b.store_id,
        "equal_feed": fixture.equal_feed,
        "equal_head_diff_retry": fixture.outcomes_a != fixture.outcomes_b,
        "equal_head_diff_consumer": fixture.status_a != fixture.status_b
            && fixture.delivery_a.token != fixture.delivery_b.token,
        "intervening_decisions": fixture.intervening_decisions,
        "max_intervening_decisions": MAX_INTERVENING,
        "interruption_stops": interruption.stops,
        "pinned_exit_recoveries_without_local": interruption.loss_restores,
        "local_new_retained_old": interruption.local_new_retained_old,
        "synced_selection_before_reply": interruption.synced_before_reply,
        "reply_after_durable_selection": interruption.reply_after,
        "exposed_unselected_replies": interruption.exposed_unselected_replies,
        "newer_local_precedes_selection": interruption.local_ahead_precedes_selection,
        "stale_package_refusals": interruption.stale_refusals,
        "future_package_refusals": interruption.future_refusals,
        "reopened_before_reply": interruption.reopened_before_reply,
        "reopened_after_reply": interruption.reopened_after_reply,
        "equal_head_accepts": head_accepts,
        "exact_selected_accepts": selected_accepts,
        "equal_head_ambiguous": equal_head_ambiguous,
        "decision_presence_checks": loss.decision_presence,
        "decision_absence_checks": loss.decision_absence,
        "retry_checks": loss.retry_checks,
        "token_ack_behavior": loss.ack_behavior,
        "restored_a": loss.restored_a,
        "restored_b": loss.restored_b,
        "no_fallback_when_selected_lost": loss.no_fallback,
        "refusal_controls": refusals.controls,
        "refusal_controls_accepted": 0,
        "local_absent_accepts": refusals.local_absent_accepts,
        "recovery_refusals": refusals.recovery_refusals,
        "pin_blocks_retirement": pin.pin_blocks_retirement,
        "retire_before_replacement_refused": pin.retire_before_replacement,
        "retire_after_release": pin.retire_after_release,
        "fresh_recovery_without_old": pin.fresh_recovery_without_old,
        "premature_retirements": pin.premature_retirements,
        "single_writer_exclusion": writer,
        "lost_effects": 0,
        "accepted_ambiguities": 0,
    });
    let structural_text = serde_json::to_string(&structural).unwrap();
    println!("\nQOREDB_LOCKGATE {structural_text}");
    let mut total = normal;
    total.add(&extra);
    let detail = json!({
        "schema": "qoredb-labs/lockgate/detail/v1",
        "protocol_sha256": protocol_hash,
        "normal_costs": normal,
        "extra_costs": extra,
        "total_costs": total,
        "store_id": fixture.info_a.store_id.to_string(),
        "feed_sha256": fixture.feed_sha256,
        "package_sha256_a": fixture.reports[0].sha256,
        "package_sha256_b": fixture.reports[1].sha256,
        "physical_bytes_a": fixture.reports[0].physical_bytes,
        "physical_bytes_b": fixture.reports[1].physical_bytes,
        "token_a_sha256": wire::sha256_hex(fixture.delivery_a.token.as_ref().unwrap().as_bytes()),
        "token_b_sha256": wire::sha256_hex(fixture.delivery_b.token.as_ref().unwrap().as_bytes()),
        "consumer_ack_a": fixture.status_a.acknowledged,
        "consumer_ack_b": fixture.status_b.acknowledged,
        "consumer_pending_a": fixture.status_a.pending_through,
        "consumer_pending_b": fixture.status_b.pending_through,
    });
    println!(
        "QOREDB_LOCKGATE_DETAIL {}",
        serde_json::to_string(&detail).unwrap()
    );
    assert_eq!(
        wire::sha256_hex(structural_text.as_bytes()),
        STRUCTURAL_SHA256
    );
}
