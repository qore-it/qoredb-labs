//! D069: check real exchanges and recovered vote payloads, not a normalized replay.
use super::*;
use order::layout as data;
use qoredb_goals::{canonical::digest_of, convergence::layout as plan};
use serde::Serialize;

mod metrics;
mod rounds;

#[derive(Clone, Copy, Default, Serialize)]
pub(super) struct Window {
    pub(super) budget_ns: u64,
    pub(super) rounds: u64,
    pub(super) jobs: u64,
    remote_bytes: u64,
    grants: u64,
    local_views: u64,
    pub(super) view_ns: u64,
    pub(super) local_view_ns: u64,
    pub(super) observe_ns: u64,
    pub(super) follow_ns: u64,
    prepare_ns: u64,
    pub(super) stage_ns: u64,
    pub(super) bind_ns: u64,
    pub(super) activate_ns: u64,
    pub(super) ack_ns: u64,
    pub(super) through_read_ns: u64,
    drain_ns: u64,
    pub(super) complete_ns: u64,
    frame_bytes: u64,
}

#[derive(Serialize)]
pub(super) struct Row {
    case: data::Case,
    pub(super) mode: &'static str,
    records: [String; 3],
    tip: String,
    input_sha256: String,
    input_bytes: u64,
    payload_bytes: u64,
    ledger_bytes: u64,
    ledger_growth: u64,
    projection_growth: u64,
    cpu_ns: u64,
    audit_ns: u64,
    reopen_ns: u64,
    pub(super) windows: [Window; 3],
}

fn inspect(root: &Path, report: &data::Report) -> Result<Vec<Row>> {
    let cases = data::schedule();
    require(
        cases.len() == 96 && cases.len() == report.samples.len(),
        "incomplete layout schedule",
    )?;
    replay(
        root,
        report.domain,
        false,
        cases.into_iter().zip(&report.samples),
        |_, _, _| Ok(()),
    )
}

pub(super) fn replay<'a>(
    root: &Path,
    domain: [u8; 16],
    addressed: bool,
    samples: impl Iterator<Item = (data::Case, &'a data::Sample)>,
    mut review: impl FnMut(usize, &[Exchange], &[Option<Value>; 2]) -> Result<()>,
) -> Result<Vec<Row>> {
    let cfg = json!({"domain":domain,"generation":1,"design":"Complete","placement":[10,20,30]});
    let mut volumes = [None, None];
    let mut observed = vec![];
    let guarded = history::waves::expected(domain, order::wave::Shape::Guarded)?;
    let reply = history::waves::expected(domain, order::wave::Shape::Reply)?;
    for (i, (case, s)) in samples.enumerate() {
        let h = &s.history;
        require(
            s.case == case
                && h.case.repeat == case.repeat
                && h.case.shape == case.shape
                && h.case.path == order::wave::Path::InlineSeal,
            "changed layout arm, order or caller",
        )?;
        let (mode, oracle) = match (case.shape, case.pending) {
            (order::wave::Shape::Guarded, false) => ("guarded", &guarded),
            (order::wave::Shape::Reply, false) => ("reply", &reply),
            (order::wave::Shape::Reply, true) => ("pending", &reply),
            _ => return Err(bad("unknown layout workload")),
        };
        require(
            (1..=h.start_ns).contains(&s.startup_ns)
                && (1..=120_000_000_000).contains(&s.audit_ns)
                && (1..=128 * 120_000_000_000).contains(&s.cpu_ns),
            "invalid layout timing",
        )?;
        waves::checked(h, oracle)?;
        waves::storage_check(h, oracle)?;
        let raw = pinned(
            &root.join(format!("wave-{i:03}.json")),
            &h.wire_sha256,
            2 << 20,
        )?;
        let trace: Vec<Exchange> = serde_json::from_slice(&raw)?;
        if addressed {
            require(
                serde_json::to_vec(&trace)? == raw,
                "noncanonical address trace",
            )?;
        }
        let options = wire::waves::Layout {
            pending: case.pending,
            slices: case.arm.slices(),
            grant: case.arm.grant(),
        };
        wire::waves::audit_layout(&trace, h, oracle, &cfg, &mut volumes, options)?;
        waves::storage::layout_ledger(h, oracle, &cfg, &volumes, case.arm.slices(), &s.readback)?;
        online::audit::selected(h, &s.records, &s.voters, case.path, &trace, domain)?;
        let windows = rounds::check(s, &trace, &oracle.runs, i as u64 + 1, addressed)?;
        review(i, &trace, &volumes)?;
        let total = |f: fn(&order::wave::Totals) -> u64| h.totals.iter().map(f).sum::<u64>();
        observed.push(Row {
            case,
            mode,
            records: s.records.clone(),
            tip: h.reopened_head.clone(),
            input_sha256: s.readback[0].input_sha256.clone(),
            input_bytes: s.readback[0].input_bytes,
            payload_bytes: s.readback[0].payload_bytes,
            ledger_bytes: total(|v| v.ledger_bytes),
            ledger_growth: total(|v| v.ledger_growth),
            projection_growth: total(|v| v.projection_growth),
            cpu_ns: s.cpu_ns,
            audit_ns: s.audit_ns,
            reopen_ns: h.reopen_ns,
            windows,
        });
    }
    Ok(observed)
}

pub(super) fn run(cli: &Cli, root: &Path, raw: &[u8], pin: &str) -> Result<ExitCode> {
    let r: data::Report = serde_json::from_slice(raw)?;
    require(
        r.schema == data::SCHEMA
            && r.plan_sha256 == sha256_hex(plan::PLAN)
            && r.qualification == "none"
            && is_sha256(&r.genesis_sha256)
            && serde_json::to_vec(&r)? == raw,
        "invalid layout report",
    )?;
    pinned(
        Path::new(required(cli, "bin")?),
        &r.binary_sha256,
        256 << 20,
    )?;
    let space = progress::delivery_space(cli)?;
    let samples = inspect(root, &r)?;
    let summary = metrics::summarize(&samples)?;
    progress::emit(
        cli,
        &json!({"schema":"qoredb-goals/verify-layout/v1",
        "verified":true,"report_sha256":pin,"plan_sha256":r.plan_sha256,"binary_sha256":r.binary_sha256,
        "space_sha256":digest_of(&space)?,"online_space_sha256":space["online_space_sha256"],
        "online_receipt_sha256":space["online_receipt_sha256"],"domain":r.domain,"genesis_sha256":r.genesis_sha256,
        "summary":summary,"model":space["summary"],"samples":samples,
        "hardware_verified":false,"deployment_authorized":false,"qualification_evidence":false,"representative":false,
        "limits":["Local trusted voters, not an authenticated remote transport, independent storage or power-loss test.",
            "The authority remains the durable quorum ledger; the serving directory is term-local.",
            "Vote payloads exclude mutation framing. Traffic includes the modeled correlation tags.",
            "A joined view still pays fresh work on each voter. No cross-request permission or lease."]}),
    )
}
