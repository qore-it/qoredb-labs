//! Independent review of the synthetic reuse handoff trace.
use super::*;

const REUSE_PROTOCOL: &[u8] =
    include_bytes!("../../../../../docs/research/handoff-reuse-protocol.md");
const REUSE_SCHEMA: &str = "qoredb-goals/handoff-reuse/v1";
const PEAK_LIMIT: u64 = 8 * 1024 * 1024 * 1024;
const ADDED_INTERVENING_NS: i64 = 10_000_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReuseReport {
    schema: String,
    synthetic: bool,
    qualification_evidence: bool,
    promotion: bool,
    deployment_authorized: bool,
    protocol_sha256: String,
    fixture_sha256: String,
    store_id: [u8; 16],
    trials: Vec<Turn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Turn {
    reuse: bool,
    stage_start_ns: u64,
    stage_ns: u64,
    stage_head: u64,
    lock_ns: u64,
    rss_before: u64,
    rss_staged: u64,
    high_water: u64,
    staged_events: u64,
    staged_terms: u64,
    limited_head: Limited,
    arm: Arm,
}

struct Checked<'a> {
    turn: &'a Turn,
    facts: Facts,
    metrics: Metrics,
    reasons: Vec<&'static str>,
}

struct PairChecked {
    delta: i64,
    ordinary: usize,
    reuse: usize,
    order: &'static str,
    scheduled_delta: i64,
    outstanding_delta: i64,
    intervening_delta: i64,
    passed: bool,
    reasons: Vec<&'static str>,
}

fn check_turn(turn: &Turn, overhead: u64) -> Result<Facts> {
    let arm = &turn.arm;
    let e = &arm.event;
    ensure(arm.shape == Shape::Dense256, "shape must be dense256")?;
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
    ensure(!arm.refresh && !e.refreshed, "refresh must be false")?;
    ensure(
        e.previous == 1
            && e.snapshot == 2
            && (3..=3 + SLOTS as u64).contains(&e.locked_head)
            && e.original_rows == 1
            && e.original_bytes == MIB4,
        "bad event prefix",
    )?;

    let clocks = [
        turn.stage_start_ns,
        turn.lock_ns,
        e.prepare_ns,
        e.wait_ns,
        e.select_ns,
        e.install_ns,
        e.hold_ns,
        arm.intervening_ns,
    ];
    ensure(clocks.iter().all(|c| *c > 0 && *c <= MAX_NS), "bad clock")?;
    ensure(turn.stage_ns <= MAX_NS, "bad stage clock")?;
    if turn.reuse {
        ensure(turn.stage_ns > 0, "reuse stage clock must be positive")?;
        ensure(
            (3..=e.locked_head).contains(&turn.stage_head),
            "bad reuse stage head",
        )?;
    } else {
        ensure(
            turn.stage_ns == 0 && turn.stage_head == 2,
            "bad ordinary stage",
        )?;
    }
    ensure(
        arm.signal_ns > 0 && arm.signal_ns <= turn.stage_start_ns,
        "bad signal clock",
    )?;
    ensure(
        turn.stage_start_ns + turn.stage_ns + e.wait_ns <= turn.lock_ns,
        "stage overlaps lock",
    )?;
    ensure(
        turn.lock_ns + e.hold_ns <= MAX_NS,
        "hold exceeds sixty seconds",
    )?;
    ensure(
        e.hold_ns >= e.select_ns + e.install_ns,
        "hold short of select+install",
    )?;
    ensure(
        arm.writer_us <= e.install_ns / 1000,
        "service writer time exceeds install",
    )?;
    let stage_end = turn.stage_start_ns + turn.stage_ns;
    for ack in &arm.acks {
        if ack.sequence <= turn.stage_head {
            ensure(ack.issue_ns <= stage_end, "receipt issued after stage")?;
        } else if turn.reuse {
            ensure(
                ack.done_ns >= turn.stage_start_ns,
                "later receipt completed before stage",
            )?;
        }
    }

    let installed_rows = if turn.reuse && arm.delta == 0 { 2 } else { 1 };
    let installed_bytes = arm.decoded[..installed_rows as usize].iter().sum::<u64>();
    ensure(
        e.installed_rows == installed_rows && e.installed_bytes == installed_bytes,
        "bad installed work",
    )?;
    ensure(
        turn.staged_events == 4 * installed_rows && turn.staged_terms == 1024 * installed_rows,
        "bad staged work",
    )?;

    let closed = e.locked_head == 1 + installed_rows;
    let count = SLOTS as u64;
    let head = 3 + count;
    let events = 9 + count;
    let payload = 6 + arm.payload_bytes[0] + arm.payload_bytes[1] + count * 1024;
    let postings = 1 + turn.staged_terms + if closed { count } else { 0 };
    let through = if closed { head } else { 1 + installed_rows };
    let cut_limited = if installed_rows == 2 {
        Limited::Index
    } else {
        Limited::Limit
    };
    let limited = if closed {
        Limited::Index
    } else {
        Limited::Limit
    };
    ensure(
        arm.observed_through == through
            && arm.observed_postings == postings
            && arm.limited == cut_limited
            && turn.limited_head == limited,
        "bad observed watermark/postings",
    )?;
    ensure(
        arm.final_head == head && arm.final_events == events && arm.final_payload_bytes == payload,
        "bad final counts",
    )?;
    ensure(
        turn.rss_before > 0
            && turn.rss_staged > 0
            && turn.high_water > 0
            && turn.rss_before <= turn.high_water
            && turn.rss_staged <= turn.high_water,
        "bad RSS",
    )?;
    Ok(Facts {
        installed_rows,
        installed_bytes,
        closed,
        min_done_ns: turn.lock_ns + e.select_ns + e.install_ns,
    })
}

fn review_turn(turn: &Turn, overhead: u64) -> Result<Checked<'_>> {
    let facts = check_turn(turn, overhead)?;
    let metrics = super::timing::schedule(&turn.arm, turn.lock_ns)?;
    let mut reasons = metrics.reasons.clone();
    if turn.high_water > PEAK_LIMIT {
        reasons.push("observed_peak");
    }
    if turn.arm.intervening_ns > LIMIT_NS {
        reasons.push("intervening_commit");
    }
    Ok(Checked {
        turn,
        facts,
        metrics,
        reasons,
    })
}

fn make_pair(
    checked: &[Checked],
    ordinary: usize,
    reuse: usize,
    order: &'static str,
) -> Result<PairChecked> {
    let o = &checked[ordinary];
    let r = &checked[reuse];
    let same = !o.turn.reuse
        && r.turn.reuse
        && o.turn.arm.shape == Shape::Dense256
        && r.turn.arm.shape == Shape::Dense256
        && o.turn.arm.delta == r.turn.arm.delta;
    ensure(same, "trial pair case differs")?;
    let scheduled_delta = r.metrics.scheduled_p99 as i64 - o.metrics.scheduled_p99 as i64;
    let outstanding_delta = r.metrics.outstanding as i64 - o.metrics.outstanding as i64;
    let intervening_delta = r.turn.arm.intervening_ns as i64 - o.turn.arm.intervening_ns as i64;
    let reasons = [
        (!o.reasons.is_empty()).then_some("ordinary_invalid"),
        (!r.reasons.is_empty()).then_some("reuse_invalid"),
        (scheduled_delta > ADDED_P99_NS).then_some("added_p99"),
        (outstanding_delta > ADDED_OUTSTANDING).then_some("added_outstanding"),
        (intervening_delta > ADDED_INTERVENING_NS).then_some("added_intervening"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    let passed = reasons.is_empty();
    Ok(PairChecked {
        delta: o.turn.arm.delta,
        ordinary,
        reuse,
        order,
        scheduled_delta,
        outstanding_delta,
        intervening_delta,
        passed,
        reasons,
    })
}

fn expect_trial(checked: &Checked, delta: i64, reuse: bool) -> Result<()> {
    let ok = checked.turn.arm.shape == Shape::Dense256
        && checked.turn.arm.delta == delta
        && checked.turn.reuse == reuse;
    ensure(ok, "bad trial order/case")
}

fn turn_row(index: usize, checked: &Checked) -> Value {
    let turn = checked.turn;
    let arm = &turn.arm;
    let e = &arm.event;
    let mut row = arm_row(index, arm, &checked.facts, Some(&checked.metrics));
    row["reuse"] = json!(turn.reuse);
    row["staged_events"] = json!(turn.staged_events);
    row["staged_terms"] = json!(turn.staged_terms);
    row["limited_head"] = json!(turn.limited_head);
    row["stage_start_ns"] = json!(turn.stage_start_ns);
    row["stage_ns"] = json!(turn.stage_ns);
    row["stage_head"] = json!(turn.stage_head);
    row["locked_head"] = json!(e.locked_head);
    row["installed_through"] = json!(e.previous + e.installed_rows);
    row["additional_bytes"] = json!(e.installed_bytes - e.original_bytes);
    row["outside_prepare_ns"] = json!(e.prepare_ns + turn.stage_ns);
    row["original_prepare_ns"] = json!(e.prepare_ns);
    row["lock_ns"] = json!(turn.lock_ns);
    row["rss_before"] = json!(turn.rss_before);
    row["rss_staged"] = json!(turn.rss_staged);
    row["high_water"] = json!(turn.high_water);
    row["reasons"] = json!(checked.reasons);
    row
}

pub(crate) fn review(raw: &[u8], pin: &str) -> Result<Value> {
    ensure(
        !raw.is_empty() && raw.len() <= MAX_INPUT,
        "trace size 1..=4 MiB",
    )?;
    ensure(is_sha256(pin) && sha256_hex(raw) == pin, "pin differs")?;
    ensure(compact(raw), "trace is not compact")?;
    let report: ReuseReport = serde_json::from_slice(raw)
        .map_err(|error| GoalError::Invalid(format!("handoff reuse trace: {error}")))?;
    let protocol = sha256_hex(REUSE_PROTOCOL);
    ensure(report.schema == REUSE_SCHEMA, "wrong schema")?;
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
    ensure(
        matches!(report.trials.len(), 2 | 4),
        "trials need 2 or 4 turns",
    )?;

    let overhead = framing(report.store_id)?;
    let mut checked = Vec::new();
    let mut peak = 0;
    for turn in &report.trials {
        ensure(turn.high_water >= peak, "process high-water RSS regressed")?;
        peak = turn.high_water;
        checked.push(review_turn(turn, overhead)?);
    }
    expect_trial(&checked[0], 1, false)?;
    expect_trial(&checked[1], 1, true)?;
    let first = make_pair(&checked, 0, 1, "ordinary_first")?;
    let pairs = if report.trials.len() == 4 {
        expect_trial(&checked[2], 0, true)?;
        expect_trial(&checked[3], 0, false)?;
        ensure(first.passed, "continued after first failure")?;
        vec![first, make_pair(&checked, 3, 2, "reuse_first")?]
    } else {
        ensure(!first.passed, "stopped before exact-fit")?;
        vec![first]
    };

    let mut trial_rows = Vec::new();
    for (index, item) in checked.iter().enumerate() {
        trial_rows.push(turn_row(index, item));
    }
    let mut pair_rows = Vec::new();
    for pair in &pairs {
        pair_rows.push(json!({
            "shape": "dense256",
            "delta": pair.delta,
            "order": pair.order,
            "ordinary_index": pair.ordinary,
            "reuse_index": pair.reuse,
            "scheduled_p99_delta_ns": pair.scheduled_delta,
            "outstanding_delta": pair.outstanding_delta,
            "intervening_delta_ns": pair.intervening_delta,
            "passed": pair.passed,
            "reasons": pair.reasons,
        }));
    }
    let root_reasons = pairs
        .iter()
        .flat_map(|pair| pair.reasons.iter().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let failed = pairs.iter().any(|pair| !pair.passed);
    let exact_reuse = (report.trials.len() == 4).then(|| &checked[2]);
    let closed_once = exact_reuse.is_some_and(|item| item.facts.closed);
    let status = if failed {
        "writer_refuted"
    } else if closed_once {
        "closed_once"
    } else {
        "prefix_only"
    };
    let cut_3_served = exact_reuse.is_some_and(|item| item.turn.arm.limited == Limited::Index);
    Ok(json!({
        "schema": "qoredb-goals/handoff-reuse-review/v1",
        "store_id": report.store_id,
        "framing_bytes": overhead,
        "status": status,
        "raw_sha256": pin,
        "fixture_sha256": report.fixture_sha256,
        "protocol_sha256": protocol,
        "synthetic": true,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "cut_3_served": cut_3_served,
        "trials": trial_rows,
        "pairs": pair_rows,
        "reasons": root_reasons,
    }))
}

#[cfg(test)]
mod tests;
