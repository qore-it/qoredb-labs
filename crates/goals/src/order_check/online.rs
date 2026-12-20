//! Verify causal index construction and measure actual caller-visible work.
use super::*;
use order::online as data;
use qoredb_goals::{canonical::digest_of, convergence::online as plan};
use serde::Serialize;

pub(super) mod audit;
mod metrics;

#[derive(Clone, Copy, Default, Serialize)]
struct Window {
    rounds: u64,
    jobs: u64,
    remote_bytes: u64,
    record_bytes: u64,
    direct_point_bytes: u64,
    direct_feed_bytes: u64,
    stage_ns: u64,
    bind_ns: u64,
    activate_ns: u64,
    observe_ns: u64,
    follow_ns: u64,
    local_calls_ns: u64,
    outside_rounds_ns: u64,
    through_ack_ns: u64,
    through_read_ns: u64,
    drain_ns: u64,
    complete_ns: u64,
    budget_ns: u64,
}

#[derive(Serialize)]
struct Row {
    mode: &'static str,
    path: data::Path,
    repeat: u8,
    tip: String,
    frames_sha256: String,
    records: [String; 3],
    cpu_ns: u64,
    startup_ns: u64,
    reopen_ns: u64,
    windows: [Window; 3],
}

fn observe(
    s: &data::Sample,
    raw: &[Exchange],
    logical: &[dispatch::audit::Window],
    bytes: [u64; 3],
) -> Result<Row> {
    let live = &s.delivery.live;
    let h = &live.history;
    let mode = match (live.case.shape, live.case.pending) {
        (order::wave::Shape::Guarded, false) => "guarded",
        (order::wave::Shape::Reply, false) => "reply",
        (order::wave::Shape::Reply, true) => "pending",
        _ => return Err(bad("unknown serving mode")),
    };
    let mut windows = [Window::default(); 3];
    let mut start = h.start_ns;
    for (g, w) in windows.iter_mut().enumerate() {
        let step = &h.steps[g];
        let paired = |f: fn(&data::Stamp) -> u64| f(&s.voters[0][g]).max(f(&s.voters[1][g]));
        w.rounds = logical[g].rounds;
        w.jobs = w.rounds * 3 - 2;
        w.remote_bytes = bytes[g];
        w.record_bytes = s.voters[0][g].body_bytes + plan::PAGE;
        w.direct_feed_bytes = s.voters[0][g].follow_bytes;
        if g != 0 {
            w.direct_point_bytes = s.voters[0][g - 1].point_bytes;
        }
        w.stage_ns = paired(|x| x.stage_ns);
        w.bind_ns = paired(|x| x.bind_ns);
        w.activate_ns = paired(|x| x.activate_ns);
        w.budget_ns = logical[g].useful * 8;
        w.through_ack_ns = step.ack_ns - start;
        w.through_read_ns = step.read_ns - start;
        w.drain_ns = step.flushed_ns - step.read_ns;
        w.complete_ns = step.end_ns - start;
        w.outside_rounds_ns = w
            .through_read_ns
            .checked_sub(logical[g].live_ns)
            .ok_or_else(|| bad("rounds exceed caller time"))?;
        for item in raw
            .iter()
            .filter(|e| e.start_ns >= start && e.finish_ns <= step.end_ns)
        {
            let req: Value = serde_json::from_str(&item.request)?;
            let call = &req["call"];
            let span = item.finish_ns - item.start_ns;
            if call["Observe"].is_array() {
                w.observe_ns += span;
                w.local_calls_ns += span;
            } else if let Some(args) = call["Read"].as_array() {
                w.local_calls_ns += span;
                if args[2]["Follow"].is_array() {
                    w.follow_ns += span;
                }
            }
        }
        require(
            w.follow_ns > 0
                && (w.observe_ns > 0) == (g > 0 && mode != "guarded")
                && w.local_calls_ns <= w.outside_rounds_ns
                && w.stage_ns + w.bind_ns + w.activate_ns <= logical[g].live_ns,
            "unpaid or overlapping serving work",
        )?;
        start = step.end_ns;
    }
    Ok(Row {
        mode,
        path: s.path,
        repeat: live.case.repeat,
        records: live.records.clone(),
        frames_sha256: digest_of(
            &live
                .probes
                .iter()
                .map(|p| &p.frames_sha256)
                .collect::<Vec<_>>(),
        )?,
        tip: h.reopened_head.clone(),
        cpu_ns: live.cpu_ns,
        startup_ns: live.ready_ns - live.launch_ns,
        reopen_ns: h.reopen_ns,
        windows,
    })
}

fn check(root: &Path, r: &data::Report, space: &Value) -> Result<Vec<Row>> {
    let agenda = data::schedule();
    require(
        agenda.len() == r.samples.len() && agenda.len() == 36,
        "incomplete online comparison",
    )?;
    let mut volumes = [None, None];
    let mut rows = Vec::new();
    for (i, ((path, case), sample)) in agenda.into_iter().zip(&r.samples).enumerate() {
        let live = &sample.delivery.live;
        require(
            sample.path == path && live.case == case,
            "changed online pair order or mode",
        )?;
        let (windows, trace) =
            dispatch::audit::checked_trace(root, i, live, r.domain, &mut volumes)?;
        let bytes = delivery::push(&sample.delivery, &trace, &windows, space, i as u64 + 1)?;
        audit::check(sample, &trace, r.domain)?;
        let current = observe(sample, &trace, &windows, bytes)?;
        if i % 2 == 1 {
            let control: &Row = &rows[i - 1];
            let other = &r.samples[i - 1].delivery.live.history;
            require(
                current.frames_sha256 == control.frames_sha256
                    && current.records == control.records
                    && live.history.cuts == other.cuts
                    && live.history.retry == other.retry
                    && current.tip == control.tip,
                "indexed answers or selected history changed",
            )?;
        }
        rows.push(current);
    }
    let scalar = &rows
        .iter()
        .find(|s| s.mode == "reply")
        .ok_or_else(|| bad("no serial caller"))?
        .records;
    require(
        rows.iter()
            .filter(|s| s.mode == "pending")
            .all(|s| &s.records == scalar),
        "grouping changed online history",
    )?;
    Ok(rows)
}

pub(super) fn run(cli: &Cli, root: &Path, raw: &[u8], pin: &str) -> Result<ExitCode> {
    let report: data::Report = serde_json::from_slice(raw)?;
    require(
        report.schema == data::SCHEMA
            && report.qualification == "none"
            && report.plan_sha256 == sha256_hex(plan::PLAN)
            && is_sha256(&report.genesis_sha256)
            && serde_json::to_vec(&report)? == raw,
        "invalid online evidence",
    )?;
    pinned(
        Path::new(required(cli, "bin")?),
        &report.binary_sha256,
        256 << 20,
    )?;
    let space = progress::delivery_space(cli)?;
    let rows = check(root, &report, &space)?;
    let summary = metrics::summarize(&rows)?;
    progress::emit(
        cli,
        &json!({
            "schema":"qoredb-goals/verify-online/v1","verified":true,"report_sha256":pin,
            "binary_sha256":report.binary_sha256,"plan_sha256":report.plan_sha256,
            "domain":report.domain,"genesis_sha256":report.genesis_sha256,
            "space_sha256":digest_of(&space)?,"delivery_space_sha256":space["delivery_space_sha256"],
            "delivery_receipt_sha256":space["delivery_receipt_sha256"],"summary":summary,
            "model":space["summary"],"samples":rows,
            "qualification_evidence":false,"hardware_verified":false,"representative":false,"deployment_authorized":false,
            "limits":[
                "Complete local voters, one missing member. The online directory is term-local and does not confer authority.",
                "Both arms pay for normal branch application. No independent storage, power-loss safety or remote timing inference.",
                "Point and Follow intervals include local tracing. Per-phase maximum voter times are inside, not additional to, the live measurements.",
                "Only three main-branch windows at policy zero with unique committed keys. Unsupported histories require the materialized path."
            ]
        }),
    )
}
