//! All source fan-outs come from a complete, separately audited D065 history.
use super::*;
use order::{dispatch as old, owner as data};
use qoredb_goals::canonical::digest_of;
use serde::Serialize;

mod audit;
mod screen;

fn previous(cli: &Cli, space: &Value, pin: &str) -> Result<(old::Report, String)> {
    require(
        pin == required(cli, "dispatch-sha256")?,
        "owner replay source changed",
    )?;
    let path = required(cli, "dispatch")?;
    let original = Cli {
        command: "verify-dispatch".into(),
        json: true,
        flags: [
            ("work".to_owned(), path.to_owned()),
            ("bin".to_owned(), required(cli, "dispatch-bin")?.to_owned()),
            ("sha256".to_owned(), pin.to_owned()),
        ]
        .into_iter()
        .collect(),
    };
    let verified = dispatch::verify(&original, space)?;
    let raw = pinned(&Path::new(path).join("report.json"), pin, 4 << 20)?;
    Ok((serde_json::from_slice(&raw)?, digest_of(&verified)?))
}

#[derive(Serialize)]
struct Row {
    arm: data::Path,
    source: usize,
    mode: &'static str,
    repeat: u8,
    decode_ns: u64,
    startup_ns: u64,
    execution_ns: u64,
    shutdown_ns: u64,
    process_cpu_ns: u64,
    empty_polls: Option<u64>,
    windows: [audit::Totals; 3],
}

fn rows(report: &data::Report, prior: &old::Report) -> Result<Vec<Row>> {
    let schedule = data::schedule();
    require(
        report.samples.len() == schedule.len(),
        "incomplete owner schedule",
    )?;
    let mut measured = vec![];
    for (case, s) in schedule.into_iter().zip(&report.samples) {
        require(s.case == case, "wrong replay source, arm or order")?;
        let src = prior
            .samples
            .get(case.source)
            .ok_or_else(|| bad("unknown source"))?;
        let windows = audit::check(s, src)?;
        let mode = match (src.case.shape, src.case.pending) {
            (order::wave::Shape::Guarded, false) => "guarded",
            (order::wave::Shape::Reply, false) => "reply",
            (order::wave::Shape::Reply, true) => "pending",
            _ => return Err(bad("unexpected owner shape")),
        };
        measured.push(Row {
            arm: case.arm,
            source: case.source,
            mode,
            repeat: src.case.repeat,
            decode_ns: s.decode_ns,
            startup_ns: s.ready_ns - s.decode_ns,
            execution_ns: s.finish_ns - s.ready_ns,
            shutdown_ns: s.joined_ns - s.finish_ns,
            process_cpu_ns: s.process_ns,
            empty_polls: s.credits.as_ref().map(|v| v.empty_polls),
            windows,
        });
    }
    Ok(measured)
}

pub(super) fn run(cli: &Cli, root: &Path, raw: &[u8], pin: &str) -> Result<ExitCode> {
    let r: data::Report = serde_json::from_slice(raw)?;
    require(
        r.schema == data::SCHEMA
            && r.plan_sha256 == sha256_hex(data::PLAN)
            && r.qualification == "none"
            && (1..=data::DESCRIPTOR).contains(&r.descriptor_bytes)
            && serde_json::to_vec(&r)? == raw,
        "invalid owner report or reservation",
    )?;
    pinned(
        Path::new(required(cli, "bin")?),
        &r.binary_sha256,
        256 << 20,
    )?;
    let funding = progress::funding(cli)?;
    let (prior, signature) = previous(cli, &funding.dispatch, &r.dispatch_sha256)?;
    let observations = rows(&r, &prior)?;
    let live = dispatch::live_owner(root, &r)?;
    let (summary, prices) = screen::evaluate(&observations, &funding)?;
    let out = json!({
        "schema":"qoredb-goals/verify-owner/v1","verified":true,"report_sha256":pin,
        "plan_sha256":r.plan_sha256,"space_sha256":digest_of(&funding.report)?,
        "binary_sha256":r.binary_sha256,"dispatch_sha256":r.dispatch_sha256,
        "dispatch_receipt_sha256":signature,"live_domain":r.live_domain,"live_genesis_sha256":r.live_genesis_sha256,
        "qualification_evidence":false,"representative":false,"hardware_verified":false,"deployment_authorized":false,
        "summary":summary,"live":live,"observations":observations,"prices":prices,
        "limits":[
            "No replay makes a decision. Serial and Ready are diagnostics, not independent parallel voters.",
            "All arms pay registration and typed packet creation; decoding and audit are reported separately.",
            "Four contexts are distinct from upstream byte operations. Continuous polling must pay even in idle time.",
            "One generated history per live mode, not a timed production comparison or protection evidence."
        ]
    });
    progress::emit(cli, &out)
}
