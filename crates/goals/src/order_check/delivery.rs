//! Bind the D067 physical transfer to each fully checked logical quorum round.
use super::*;
use data::Path as Arm;
use order::delivery as data;
use qoredb_goals::{canonical::digest_of, convergence::delivery as plan};
use serde::Serialize;

mod frame;
mod metrics;

#[derive(Serialize, Default, Clone, Copy)]
struct Cost {
    rounds: u64,
    attempts: u64,
    compact: u64,
    checks: u64,
    logical_remote_bytes: u64,
    remote_bytes: u64,
    body_bytes: u64,
    offer_ns: u64,
    confirmation_ns: u64,
    offer_codec_ns: u64,
    confirmation_codec_ns: u64,
    outside_ns: u64,
    budget_ns: u64,
    ack_ns: u64,
    complete_ns: u64,
    optimistic_codec_fits: Option<[bool; 2]>,
}

#[derive(Serialize)]
struct Row {
    arm: Arm,
    mode: &'static str,
    repeat: u8,
    cpu_ns: u64,
    through_drain_ns: u64,
    startup_ns: u64,
    election_ns: u64,
    reopen_ns: u64,
    records: [String; 3],
    fanouts_sha256: String,
    windows: [Cost; 3],
}

fn check_times(f: &data::Frame, round: &order::dispatch::Span, items: &[&Exchange]) -> Result<()> {
    require(
        f.before_ns > 0
            && f.after_ns > 0
            && items.iter().all(|e| {
                e.start_ns
                    .checked_sub(round.begin)
                    .is_some_and(|n| n >= f.before_ns)
                    && round
                        .end
                        .checked_sub(e.finish_ns)
                        .is_some_and(|n| n >= f.after_ns)
            }),
        "delivery work not inside round gaps",
    )
}

fn account(cost: &mut Cost, items: &[&Exchange], f: Option<&data::Frame>, path: Arm) -> Result<()> {
    let mut request = 0;
    let mut reply = 0;
    let mut frames = 0;
    for e in items {
        let p: Value = serde_json::from_str(&e.request)?;
        if p["member"] == 0 {
            continue;
        }
        request += e.request.len() as u64 + 4;
        frames += 1;
        if let Some(r) = &e.response {
            reply += r.len() as u64 + 4;
            frames += 1;
        }
    }
    cost.attempts += items.len() as u64;
    cost.logical_remote_bytes += request + reply;
    let Some(f) = f else {
        cost.remote_bytes += request + reply + frames * plan::TAG_BYTES;
        return Ok(());
    };
    frame::check(f, path, items)?;
    cost.compact += 1;
    if f.body_bytes == 0 {
        cost.remote_bytes += 2 * plan::CHECK_BYTES + plan::REPLY_BYTES;
        cost.confirmation_codec_ns += f.before_ns + f.after_ns;
    } else {
        let copies = u64::from((f.copied & 6).count_ones());
        let requests = u64::from(f.requested.count_ones());
        cost.remote_bytes += (2 + 2 * requests) * plan::NOTICE_BYTES
            + copies * f.body_bytes
            + reply
            + plan::TAG_BYTES;
        cost.body_bytes += f.body_bytes;
        cost.offer_codec_ns += f.before_ns + f.after_ns;
    }
    Ok(())
}

pub(super) fn push_round(
    span: &order::dispatch::Span,
    items: &[&Exchange],
    frame: Option<&data::Frame>,
) -> Result<u64> {
    if let Some(f) = frame {
        check_times(f, span, items)?;
    }
    let mut cost = Cost::default();
    account(&mut cost, items, frame, Arm::Push)?;
    Ok(cost.remote_bytes)
}

pub(super) fn push(
    s: &data::Sample,
    trace: &[Exchange],
    logical: &[dispatch::audit::Window],
    space: &Value,
    session: u64,
) -> Result<[u64; 3]> {
    require(s.path == Arm::Push, "expected direct delivery")?;
    Ok(inspect(s, trace, logical, space, session)?
        .windows
        .map(|w| w.remote_bytes))
}

fn inspect(
    s: &data::Sample,
    trace: &[Exchange],
    logical: &[dispatch::audit::Window],
    space: &Value,
    session: u64,
) -> Result<Row> {
    let live = &s.live;
    let history = &live.history;
    let mode = match (live.case.shape, live.case.pending) {
        (order::wave::Shape::Guarded, false) => "guarded",
        (order::wave::Shape::Reply, false) => "reply",
        (order::wave::Shape::Reply, true) => "pending",
        _ => return Err(bad("unexpected delivery mode")),
    };
    let mut frames = s.frames.iter();
    // Election and initial view, then eight begins or three groups with six guarded observations.
    let mut sequence = 1 + 2 + if mode == "guarded" { 3 * 8 + 6 } else { 8 };
    let mut windows = [Cost::default(); 3];
    for round in &live.rounds {
        let g = history
            .steps
            .iter()
            .position(|step| step.end_ns >= round.end)
            .ok_or_else(|| bad("unassigned fanout"))?;
        let w = windows
            .get_mut(g)
            .ok_or_else(|| bad("unknown delivery window"))?;
        let items = trace
            .iter()
            .filter(|e| e.start_ns >= round.begin && e.finish_ns <= round.end)
            .collect::<Vec<_>>();
        require(
            items.len() == round.count && matches!(items.len(), 2 | 3),
            "incomplete transfer round",
        )?;
        let f = if round.count == 3 && s.path != Arm::Resident {
            let f = frames.next().ok_or_else(|| bad("missing compact frame"))?;
            require(
                f.session == session && sequence == f.sequence,
                "reused or skipped transfer ticket",
            )?;
            sequence += 1;
            check_times(f, round, &items)?;
            Some(f)
        } else {
            None
        };
        account(w, &items, f, s.path)?;
    }
    require(frames.next().is_none(), "unused transfer frame")?;
    let mut start = history.start_ns;
    require(
        logical.len() == 3 && history.steps.len() == 3,
        "missing delivery window",
    )?;
    for (g, w) in windows.iter_mut().enumerate() {
        let l = &logical[g];
        let step = &history.steps[g];
        w.offer_ns = l.phases.offer_ns;
        w.confirmation_ns = l.phases.inspect_ns;
        w.outside_ns = l.outside_ns;
        w.rounds = l.rounds;
        w.checks = l
            .rounds
            .checked_sub(3)
            .ok_or_else(|| bad("lost publication phases"))?;
        w.budget_ns = l.useful * 8;
        w.ack_ns = step.ack_ns - start;
        w.complete_ns = step.end_ns - start;
        if s.path != Arm::Resident {
            require(
                w.compact == w.checks + 1
                    && w.body_bytes != 0
                    && w.offer_codec_ns + w.confirmation_codec_ns <= w.outside_ns,
                "unreconciled delivery charge",
            )?;
            w.optimistic_codec_fits = Some(metrics::screen(space, w, s.path, mode, g)?);
        }
        start = step.end_ns;
    }
    let fanouts_sha256 = digest_of(
        &live
            .probes
            .iter()
            .map(|v| &v.frames_sha256)
            .collect::<Vec<_>>(),
    )?;
    Ok(Row {
        arm: s.path,
        mode,
        repeat: live.case.repeat,
        cpu_ns: live.cpu_ns,
        through_drain_ns: history.drained_ns - history.start_ns,
        startup_ns: live.ready_ns - live.launch_ns,
        election_ns: live.elected_ns - live.ready_ns,
        reopen_ns: history.reopen_ns,
        records: live.records.clone(),
        fanouts_sha256,
        windows,
    })
}

fn check(root: &Path, r: &data::Report, space: &Value) -> Result<Vec<Row>> {
    let schedule = data::schedule();
    require(
        schedule.len() == r.samples.len() && schedule.len() == 48,
        "incomplete delivery schedule",
    )?;
    let mut volumes = [None, None];
    let mut rows = Vec::new();
    let mut session = 0;
    for (i, ((path, case), s)) in schedule.into_iter().zip(&r.samples).enumerate() {
        require(
            path == s.path && case == s.live.case,
            "wrong delivery path, order or workload",
        )?;
        let (logical, trace) =
            dispatch::audit::checked_trace(root, i, &s.live, r.domain, &mut volumes)?;
        session += u64::from(path != Arm::Resident);
        let row = inspect(s, &trace, &logical, space, session)?;
        let first = &r.samples[i - i % 4].live;
        require(
            first.records == s.live.records
                && first.history.cuts == s.live.history.cuts
                && first.history.retry == s.live.history.retry
                && first.probes.iter().map(|p| &p.frames_sha256).eq(s
                    .live
                    .probes
                    .iter()
                    .map(|p| &p.frames_sha256)),
            "unmatched delivery histories",
        )?;
        rows.push(row);
    }
    let reply = &rows
        .iter()
        .find(|x| x.mode == "reply")
        .ok_or_else(|| bad("lost scalar caller"))?
        .records;
    require(
        rows.iter()
            .filter(|x| x.mode == "pending")
            .all(|r| &r.records == reply),
        "pending caller changed the chosen records",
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
        "invalid delivery report",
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
            "schema":"qoredb-goals/verify-delivery/v1","verified":true,
            "plan_sha256":report.plan_sha256,"report_sha256":pin,"binary_sha256":report.binary_sha256,
            "genesis_sha256":report.genesis_sha256,"domain":report.domain,
            "space_sha256":digest_of(&space)?,"owner_receipt_sha256":space["owner_receipt_sha256"],
            "summary":summary,"model":space["summary"],"samples":rows,
            "qualification_evidence":false,"representative":false,"hardware_verified":false,"deployment_authorized":false,
            "limits":["Local trusted endpoints and generated histories only. No hardware protection or remote timing inference.",
              "Remote bytes include modeled tags. A logged missing attempt is not a delivered body.",
              "The isolated replay is a Resident logical check; only live intervals measure the delivery path.",
              "Optimistic codec screen omits dispatch and charges the fastest flight. It cannot promote a transport."]
        }),
    )
}
