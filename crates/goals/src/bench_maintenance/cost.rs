//! Independent review of the synthetic handoff cost boundary trace.
use crate::bench_server::matched::{Result, ensure};
use qoredb_goals::{
    GoalError,
    canonical::{is_sha256, sha256_hex},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
pub(super) mod reuse;
mod timing;
use timing::{Metrics, check_timed};

const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/handoff-cost-protocol.md");
const SCHEMA: &str = "qoredb-goals/handoff-cost/v1";
const MAX_INPUT: usize = 4 * 1024 * 1024;
const MIB4: u64 = 4 * 1024 * 1024;
const MAX_NS: u64 = 60_000_000_000;
const HORIZON_NS: u64 = 2_000_000_000;
const LIMIT_NS: u64 = 100_000_000;
const ADDED_P99_NS: i64 = 10_000_000;
const ADDED_OUTSTANDING: i64 = 8;
const SLOTS: usize = 1200;
const LANES: usize = 8;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    schema: String,
    synthetic: bool,
    qualification_evidence: bool,
    promotion: bool,
    deployment_authorized: bool,
    protocol_sha256: String,
    fixture_sha256: String,
    store_id: [u8; 16],
    matrix: Vec<Arm>,
    timed: Vec<Arm>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Deserialize, Serialize)]
enum Shape {
    #[serde(rename = "sparse")]
    Sparse,
    #[serde(rename = "dense256")]
    Dense256,
    #[serde(rename = "overflow257")]
    Overflow257,
}

impl Shape {
    fn postings(self) -> u64 {
        match self {
            Self::Sparse => 5,
            Self::Dense256 => 1024,
            Self::Overflow257 => 4,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Limited {
    Index,
    Limit,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    previous: u64,
    snapshot: u64,
    locked_head: u64,
    original_rows: u64,
    original_bytes: u64,
    refreshed: bool,
    installed_rows: u64,
    installed_bytes: u64,
    prepare_ns: u64,
    wait_ns: u64,
    select_ns: u64,
    install_ns: u64,
    hold_ns: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ack {
    slot: u64,
    due_ns: u64,
    issue_ns: u64,
    done_ns: u64,
    sequence: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arm {
    shape: Shape,
    delta: i64,
    refresh: bool,
    payload_bytes: [u64; 2],
    decoded: [u64; 2],
    event: Event,
    writer_us: u64,
    signal_ns: u64,
    intervening_ns: u64,
    acks: Vec<Ack>,
    observed_through: u64,
    observed_postings: u64,
    limited: Limited,
    final_head: u64,
    final_events: u64,
    final_payload_bytes: u64,
}

struct Facts {
    installed_rows: u64,
    installed_bytes: u64,
    closed: bool,
    min_done_ns: u64,
}

struct TimedChecked<'a> {
    arm: &'a Arm,
    facts: Facts,
    metrics: Metrics,
}

struct PairChecked {
    delta: i64,
    control: usize,
    refresh: usize,
    order: &'static str,
    scheduled_delta: i64,
    outstanding_delta: i64,
    passed: bool,
    reasons: Vec<&'static str>,
}

fn compact(bytes: &[u8]) -> bool {
    let (mut quoted, mut escaped) = (false, false);
    for &byte in bytes {
        match (quoted, escaped, byte) {
            (true, true, _) => escaped = false,
            (true, false, b'\\') => escaped = true,
            (true, false, b'"') => quoted = false,
            (false, _, b'"') => quoted = true,
            (false, _, b' ' | b'\n' | b'\r' | b'\t') => return false,
            _ => {}
        }
    }
    !quoted
}

// The request IDs, entity names, sequence numbers and times all have
// identical widths at 2 and 3. ASCII bodies need no JSON escaping.
fn framing(id: [u8; 16]) -> Result<u64> {
    let events: Vec<_> = (0..4)
        .map(|ordinal| {
            json!({
                "id":{"transaction":2,"ordinal":ordinal},
                "entity":format!("doc/2/{ordinal}"),"event_time":2,
                "predecessor":null,"prior_live":null,
                "operation":{"kind":"put","payload":""}
            })
        })
        .collect();
    let frame = json!({"store_id":id,"sequence":2,"request_id":"large-2","events":events});
    Ok(serde_json::to_vec(&frame)?.len() as u64)
}

fn check_arm(arm: &Arm, matrix: bool, overhead: u64) -> Result<Facts> {
    ensure((-1..=1).contains(&arm.delta), "bad delta")?;
    let second = u64::try_from(MIB4 as i64 + arm.delta)
        .map_err(|_| GoalError::Invalid("bad decoded".into()))?;
    ensure(arm.decoded == [MIB4, second], "bad decoded")?;
    for (&payload, decoded) in arm.payload_bytes.iter().zip(arm.decoded) {
        ensure(
            payload == decoded - overhead,
            "payload differs from calibrated frame",
        )?;
    }

    let e = &arm.event;
    let prefix = e.previous == 1
        && e.snapshot == 2
        && e.locked_head == 3
        && e.original_rows == 1
        && e.original_bytes == MIB4;
    ensure(prefix, "bad event prefix")?;
    let clocks = [
        e.prepare_ns,
        e.wait_ns,
        e.select_ns,
        e.install_ns,
        e.hold_ns,
    ];
    ensure(
        clocks.iter().all(|c| *c > 0 && *c <= MAX_NS),
        "bad event clock",
    )?;
    let signal = arm.signal_ns <= MAX_NS && arm.signal_ns <= e.select_ns;
    let wait = arm.intervening_ns > 0 && arm.intervening_ns <= MAX_NS;
    ensure(signal && wait, "bad signal/intervening clock")?;
    ensure((arm.signal_ns == 0) == matrix, "bad signal clock")?;
    let min_done_ns = e.select_ns + e.install_ns;
    ensure(e.hold_ns >= min_done_ns, "hold short of select+install")?;
    ensure(
        arm.writer_us <= e.install_ns / 1000,
        "service writer time exceeds install",
    )?;
    ensure(e.refreshed == arm.refresh, "bad refresh flag")?;

    let installed_rows = if arm.refresh && arm.delta <= 0 { 2 } else { 1 };
    let installed_bytes = arm.decoded[..installed_rows as usize].iter().sum::<u64>();
    let installed = e.installed_rows == installed_rows && e.installed_bytes == installed_bytes;
    ensure(installed, "bad installed work")?;
    let closed = installed_rows == 2;

    let count = arm.acks.len() as u64;
    ensure(
        arm.acks.len() == if matrix { 0 } else { SLOTS },
        "bad ACK count",
    )?;
    let head = 3 + count;
    let events = 9 + count;
    let payload = 6 + arm.payload_bytes[0] + arm.payload_bytes[1] + count * 1024;
    let postings = 1 + installed_rows * arm.shape.postings() + if closed { count } else { 0 };
    let through = if closed { head } else { 2 };
    let limited = [Limited::Limit, Limited::Index][usize::from(closed)];
    let observed = arm.observed_through == through
        && arm.observed_postings == postings
        && arm.limited == limited;
    ensure(observed, "bad observed watermark/postings")?;
    let finals =
        arm.final_head == head && arm.final_events == events && arm.final_payload_bytes == payload;
    ensure(finals, "bad final counts")?;
    Ok(Facts {
        installed_rows,
        installed_bytes,
        closed,
        min_done_ns,
    })
}

fn make_pair(
    checked: &[TimedChecked],
    control: usize,
    refresh: usize,
    order: &'static str,
) -> Result<PairChecked> {
    let c = &checked[control];
    let r = &checked[refresh];
    let same = !c.arm.refresh
        && r.arm.refresh
        && c.arm.shape == Shape::Dense256
        && r.arm.shape == Shape::Dense256
        && c.arm.delta == r.arm.delta;
    ensure(same, "timed pair case differs")?;
    let scheduled_delta = r.metrics.scheduled_p99 as i64 - c.metrics.scheduled_p99 as i64;
    let outstanding_delta = r.metrics.outstanding as i64 - c.metrics.outstanding as i64;
    let reasons = [
        (!c.metrics.reasons.is_empty()).then_some("control_invalid"),
        (!r.metrics.reasons.is_empty()).then_some("refresh_invalid"),
        (scheduled_delta > ADDED_P99_NS).then_some("added_p99"),
        (outstanding_delta > ADDED_OUTSTANDING).then_some("added_outstanding"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    let passed = reasons.is_empty();
    Ok(PairChecked {
        delta: c.arm.delta,
        control,
        refresh,
        order,
        scheduled_delta,
        outstanding_delta,
        passed,
        reasons,
    })
}

fn expect_timed(checked: &TimedChecked, delta: i64, refresh: bool) -> Result<()> {
    let ok = checked.arm.shape == Shape::Dense256
        && checked.arm.delta == delta
        && checked.arm.refresh == refresh;
    ensure(ok, "bad timed arm order/case")
}

fn arm_row(index: usize, arm: &Arm, facts: &Facts, metrics: Option<&Metrics>) -> Value {
    let e = &arm.event;
    let discarded = u64::from(e.refreshed);
    let mut row = json!({
        "index": index, "shape": arm.shape, "delta": arm.delta,
        "refresh": arm.refresh, "payload_bytes": arm.payload_bytes, "decoded": arm.decoded,
        "installed_rows": facts.installed_rows, "installed_bytes": facts.installed_bytes,
        "discarded_rows":discarded*e.original_rows,"discarded_bytes":discarded*e.original_bytes,
        "analyzed_rows":facts.installed_rows+discarded*e.original_rows,
        "analyzed_bytes":facts.installed_bytes+discarded*e.original_bytes,
        "outside_prepare_ns":e.prepare_ns,"discarded_prepare_ns":discarded*e.prepare_ns,
        "wait_ns":e.wait_ns,"select_ns":e.select_ns,"install_ns":e.install_ns,
        "service_writer_us":arm.writer_us,
        "closed": facts.closed, "observed_through": arm.observed_through,
        "observed_postings": arm.observed_postings, "limited": arm.limited,
        "final_head": arm.final_head, "final_events": arm.final_events,
        "final_payload_bytes": arm.final_payload_bytes, "signal_ns": arm.signal_ns,
        "intervening_ns": arm.intervening_ns, "hold_ns": arm.event.hold_ns, "reasons": [],
    });
    if let Some(m) = metrics {
        row["acknowledged_by_horizon"] = json!(m.acknowledged);
        row["required_acknowledged"] = json!(99 * SLOTS as u64 / 100);
        row["unissued"] = json!(m.unissued);
        row["outstanding"] = json!(m.outstanding);
        row["max_ack_gap_ns"] = json!(m.max_ack_gap);
        row["last_ack_ns"] = json!(m.last_ack);
        row["after_horizon_ns"] = json!(m.last_ack.saturating_sub(HORIZON_NS));
        row["issue_p99_ns"] = json!(m.issue_p99);
        row["queue_p99_ns"] = json!(m.queue_p99);
        row["issued_by_horizon"] = json!(SLOTS as u64 - m.unissued);
        row["due_during_hold"] = json!(m.due_during_hold);
        row["issued_during_hold"] = json!(m.issued_during_hold);
        row["first_ack_ns"] = json!(m.first_ack);
        row["scheduled_p99_ns"] = json!(m.scheduled_p99);
        row["max_hold_ns"] = json!(arm.event.hold_ns);
        row["reasons"] = json!(m.reasons);
    }
    row
}

pub(crate) fn review(raw: &[u8], pin: &str) -> Result<Value> {
    ensure(
        !raw.is_empty() && raw.len() <= MAX_INPUT,
        "trace size 1..=4 MiB",
    )?;
    ensure(is_sha256(pin) && sha256_hex(raw) == pin, "pin differs")?;
    ensure(compact(raw), "trace is not compact")?;
    let report: Report = serde_json::from_slice(raw)
        .map_err(|error| GoalError::Invalid(format!("handoff cost trace: {error}")))?;
    let protocol = sha256_hex(PROTOCOL);
    ensure(report.schema == SCHEMA, "wrong schema")?;
    let flags = report.synthetic
        && !report.qualification_evidence
        && !report.promotion
        && !report.deployment_authorized;
    ensure(flags, "non-qualifying flags required")?;
    ensure(
        report.protocol_sha256 == protocol,
        "protocol digest differs",
    )?;
    let fixture =
        is_sha256(&report.fixture_sha256) && report.fixture_sha256.bytes().any(|byte| byte != b'0');
    ensure(fixture, "bad fixture digest")?;

    let mut matrix_rows = Vec::new();
    let mut seen = BTreeSet::new();
    let overhead = framing(report.store_id)?;
    for (index, arm) in report.matrix.iter().enumerate() {
        ensure(
            seen.insert((arm.shape, arm.delta, arm.refresh)),
            "duplicate matrix case",
        )?;
        let facts = check_arm(arm, true, overhead)?;
        matrix_rows.push(arm_row(index, arm, &facts, None));
    }
    ensure(
        report.matrix.len() == 18 && seen.len() == 18,
        "matrix needs 18 cases",
    )?;

    ensure(
        matches!(report.timed.len(), 2 | 4),
        "timed needs 2 or 4 arms",
    )?;
    let mut timed_checked = Vec::new();
    for arm in &report.timed {
        let facts = check_arm(arm, false, overhead)?;
        let metrics = check_timed(arm, &facts)?;
        timed_checked.push(TimedChecked {
            arm,
            facts,
            metrics,
        });
    }
    expect_timed(&timed_checked[0], 1, false)?;
    expect_timed(&timed_checked[1], 1, true)?;
    let first = make_pair(&timed_checked, 0, 1, "control_first")?;
    let pairs = if report.timed.len() == 4 {
        expect_timed(&timed_checked[2], 0, true)?;
        expect_timed(&timed_checked[3], 0, false)?;
        ensure(first.passed, "continued after first failure")?;
        vec![first, make_pair(&timed_checked, 3, 2, "refresh_first")?]
    } else {
        ensure(!first.passed, "stopped before exact-fit")?;
        vec![first]
    };

    let mut timed_rows = Vec::new();
    for (index, checked) in timed_checked.iter().enumerate() {
        let row = arm_row(index, checked.arm, &checked.facts, Some(&checked.metrics));
        timed_rows.push(row);
    }
    let mut pair_rows = Vec::new();
    for pair in &pairs {
        pair_rows.push(json!({
            "shape": "dense256", "delta": pair.delta, "order": pair.order,
            "control_index": pair.control, "refresh_index": pair.refresh,
            "scheduled_p99_delta_ns": pair.scheduled_delta,
            "outstanding_delta": pair.outstanding_delta,
            "passed": pair.passed, "reasons": pair.reasons,
        }));
    }
    let root_reasons = pairs
        .iter()
        .flat_map(|pair| pair.reasons.iter().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let status = if pairs.iter().all(|pair| pair.passed) {
        "within_bounds"
    } else {
        "refuted"
    };
    Ok(json!({
        "schema": "qoredb-goals/handoff-cost-review/v1",
        "store_id":report.store_id,"framing_bytes":overhead,
        "status": status, "raw_sha256": pin, "fixture_sha256": report.fixture_sha256,
        "protocol_sha256": protocol, "synthetic": true, "qualification_evidence": false,
        "promotion": false, "deployment_authorized": false, "matrix": matrix_rows,
        "timed": timed_rows, "pairs": pair_rows, "reasons": root_reasons,
    }))
}

#[cfg(test)]
mod tests;
