//! The measured foreground offer loop.
//!
//! The window epoch is supplied by the caller. The seed cut is published as the
//! first action at that epoch, then every client operation is offered at its own
//! wall-clock instant. When both are ready, the earlier eligible instant wins:
//! an inline audit page never preempts an already-overdue foreground offer.
//!
//! Latency uses the monotonic clock only. Each raw row carries the offered,
//! product-start and product-end stamps relative to that epoch, so offered-to-end,
//! offer-to-start queueing and the product call span stay separable.

use std::time::{Duration, Instant};

use qoredb::{Cut, Store};
use serde_json::json;

use super::telemetry::OperationTrace;
use super::{Client, Step};
use crate::audit_study::lane::Lane;
use crate::audit_study::{
    OPS_PER_CYCLE, Result, SLOT_FEED, SLOT_POINT, SLOT_RANGE, SLOT_WRITE, class_name,
};

pub fn run(
    client: &mut Client,
    store: &mut Store,
    lane: &mut Lane,
    epoch: Instant,
    initial_cut: Cut,
) -> Result<()> {
    client.begin_window(epoch);
    if let Err(error) = lane.publish(initial_cut) {
        client.stop = Some("audit_error");
        client.fail(json!({"op": "publish_initial", "detail": error}));
        return Ok(());
    }
    let initial_progress = lane.progress();
    client.sample_audit(Instant::now(), &initial_progress);
    let deadline_at = epoch + Duration::from_millis(client.options.max_wall_ms);
    let interval_ns = client.options.paced_interval_us as u128 * 1_000;
    let total = client.options.offered_ops();
    for op_index in 0..total {
        let due = epoch + Duration::from_nanos((interval_ns * op_index as u128) as u64);
        loop {
            let now = Instant::now();
            if now >= deadline_at {
                client.wall_hit = true;
                client.stop = Some("wall_cap");
                return Ok(());
            }
            let audit_instant = lane.next_due();
            if let Some(next) = audit_instant
                && now >= next
                && next <= due
            {
                if let Err(error) = lane.run_due(Instant::now()) {
                    client.stop = Some("audit_error");
                    client.fail(json!({"op": "audit", "detail": error}));
                    return Ok(());
                }
                continue;
            }
            if now >= due {
                break;
            }
            let wake = audit_instant.map_or(due, |next| next.min(due));
            let remaining = deadline_at
                .checked_duration_since(now)
                .unwrap_or(Duration::ZERO);
            let wait = wake
                .saturating_duration_since(now)
                .min(remaining)
                .min(Duration::from_millis(50));
            if !wait.is_zero() {
                std::thread::sleep(wait);
            }
        }
        let cycle = op_index / OPS_PER_CYCLE;
        let slot = (op_index % OPS_PER_CYCLE) as usize;
        let mut call_started = Instant::now();
        let (product_end, step) = match slot {
            SLOT_WRITE => client.write(store, lane, cycle, &mut call_started),
            SLOT_POINT => client.point(store, cycle, &mut call_started),
            SLOT_RANGE => client.range(store, cycle, &mut call_started),
            SLOT_FEED => client.feed(store, cycle, &mut call_started),
            _ => unreachable!("every plan slot is known"),
        };
        let write = client.take_write_timing();
        client.counts[slot].attempted += 1;
        let progress = lane.progress();
        let sampled_at = Instant::now();
        let outcome = match step {
            Step::Ok => {
                client.counts[slot].completed += 1;
                "ok"
            }
            Step::Mismatch(detail) => {
                client.counts[slot].errors += 1;
                client.fail(json!({
                    "op": class_name(slot),
                    "cycle": cycle,
                    "detail": detail,
                }));
                if client.stop.is_none() {
                    client.stop = Some("verification_mismatch");
                }
                "mismatch"
            }
            Step::CallError(error) => {
                client.counts[slot].errors += 1;
                client.fail(json!({
                    "op": class_name(slot),
                    "cycle": cycle,
                    "error": error,
                }));
                if client.stop.is_none() {
                    client.stop = Some("operation_error");
                }
                "error"
            }
            Step::Fatal(error) => {
                client.counts[slot].errors += 1;
                client.fail(json!({
                    "op": class_name(slot),
                    "cycle": cycle,
                    "error": error,
                }));
                if client.stop.is_none() {
                    client.stop = Some("audit_error");
                }
                "error"
            }
        };
        client.record_operation(OperationTrace {
            slot,
            cycle,
            offer: due,
            start: call_started,
            end: product_end,
            sample_at: sampled_at,
            outcome,
            write,
            progress: &progress,
        });
        client.sample_audit(sampled_at, &progress);
        if product_end > deadline_at {
            client.wall_hit = true;
            if client.stop.is_none() {
                client.stop = Some("wall_cap");
            }
        }
        if client.stop.is_some() {
            return Ok(());
        }
        if slot == SLOT_WRITE && client.committed_bytes > client.options.max_write_bytes {
            client.stop = Some("write_volume_cap");
            return Ok(());
        }
    }
    Ok(())
}
