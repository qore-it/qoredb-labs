//! Continuous three-window histories. Preparation never counts as a release.
use super::*;
use history::waves::{Expected, expected};
use order::wave::{self, Case, Copy as Image, Path as Schedule, Sample, Shape, WIDTH};
use std::collections::BTreeSet;

mod report;
pub(in crate::order_check) mod storage;
#[cfg(test)]
mod tests;

const LIMIT: u64 = 120_000_000_000;

#[derive(Default)]
pub(super) struct Bill {
    useful: u64,
    packets: u64,
    wire: u64,
    release: u64,
    voting: u64,
    application: u64,
    ledger: u64,
    no_commit: u64,
    build: u64,
    fork: u64,
    verify: u64,
    install: u64,
    preparing: u64,
    overlap: u64,
    concurrent: u64,
    abandoned: u64,
    unused_ns: u64,
    copied: u64,
    clones: u64,
    catalog_bytes: u64,
    allocated: u64,
    witness_bytes: u64,
    ledger_growth: u64,
    projection_growth: u64,
    retires: u64,
    retire_ns: u64,
    caller: u64,
    waiting: u64,
}

pub(in crate::order_check) fn checked(s: &Sample, h: &Expected) -> Result<()> {
    let count = s.case.releases();
    let k = count * WIDTH;
    require(
        s.steps.len() == count
            && s.cuts == h.cuts[..=k]
            && s.recovered == s.cuts
            && s.views_sha256 == h.views_sha256
            && s.reopened_views_sha256 == s.views_sha256
            && s.retry.as_array().is_some_and(|r| r.len() == count)
            && s.live_retries_sha256 == qoredb_goals::canonical::digest_of(&s.retry)?
            && s.reopened_head == h.runs[count - 1].tip["digest"]
            && s.start_ns < s.abandoned_ns
            && s.abandoned_ns <= s.drained_ns
            && (s.abandoned_ns < s.drained_ns || s.case.path == Schedule::InlineSeal)
            && s.drained_ns <= LIMIT
            && (1..=LIMIT).contains(&s.reopen_ns),
        "wrong published history, recovery or retry length",
    )?;
    let mut prev = s.start_ns;
    for (g, step) in s.steps.iter().enumerate() {
        let delayed = g > 0 && s.case.shape == Shape::Reply;
        let launch = g == 0 || !s.case.advance();
        require(
            prev <= step.inputs_ns
                && (prev < step.inputs_ns) == delayed
                && step.inputs_ns <= step.launched_ns
                && (step.inputs_ns < step.launched_ns) == launch
                && step.launched_ns <= step.release_ns
                && (step.launched_ns == step.release_ns) == (s.case.path == Schedule::InlineSeal)
                && step.release_ns < step.ack_ns
                && step.ack_ns < step.read_ns
                && step.read_ns <= step.flushed_ns
                && (step.read_ns < step.flushed_ns) == (s.case.path == Schedule::InlineSeal)
                && step.flushed_ns <= step.end_ns
                && step.end_ns <= s.abandoned_ns,
            "caller, preparation, release, read or drain out of order",
        )?;
        require(
            step.tip == h.runs[g].tip["digest"]
                && step.decisions == h.runs[g].plan["outcomes"]
                && s.retry[g] == step.decisions
                && step.delivered == h.delivered[g],
            "wrong selected head, outcomes, subscription or retries",
        )?;
        prev = step.end_ns;
    }
    Ok(())
}

pub(in crate::order_check) fn storage_check(s: &Sample, h: &Expected) -> Result<()> {
    let mut bill = Bill::default();
    storage::check(s, h, &mut bill)
}

pub(in crate::order_check) fn storage_ledger(
    s: &Sample,
    h: &Expected,
    cfg: &Value,
    volumes: &[Option<Value>; 2],
) -> Result<()> {
    storage::ledger(s, h, cfg, volumes)
}

pub(super) fn replay(root: &Path, report: &wave::Report) -> Result<Value> {
    let cases = wave::schedule();
    require(
        report.schema == wave::SCHEMA
            && report.profile == order::PROFILE
            && report.qualification == "none"
            && is_sha256(&report.genesis_sha256)
            && report.samples.len() == cases.len(),
        "not a complete wave study",
    )?;
    let cfg =
        json!({"domain":report.domain,"generation":1,"design":"Complete","placement":[10,20,30]});
    let mut volumes = [None, None];
    let mut rows = vec![];
    let histories = wave::SHAPES
        .map(|s| expected(report.domain, s))
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    for (i, (case, s)) in cases.into_iter().zip(&report.samples).enumerate() {
        let mut check = || -> Result<_> {
            require(case == s.case, "changed wave schedule")?;
            let h = &histories[wave::SHAPES
                .iter()
                .position(|p| *p == case.shape)
                .expect("known shape")];
            checked(s, h)?;
            let mut bill = Bill {
                useful: h.runs[..s.steps.len()].iter().map(|r| r.useful).sum(),
                ..Bill::default()
            };
            storage::check(s, h, &mut bill)?;
            let packet_file = root.join(format!("wave-{i:03}.json"));
            let trace: Vec<Exchange> =
                serde_json::from_slice(&pinned(&packet_file, &s.wire_sha256, 2 * 1024 * 1024)?)?;
            let charges = wire::waves::audit(&trace, s, h, &cfg, &mut volumes)?;
            bill.packets = trace.len() as u64;
            bill.wire = charges.bytes;
            bill.release = charges.release;
            bill.voting = charges.voting;
            bill.application = charges.application;
            bill.ledger = charges.ledger;
            bill.no_commit = charges.no_commit;
            bill.caller = charges.caller;
            bill.waiting = charges.waiting;
            storage::ledger(s, h, &cfg, &volumes)?;
            Ok((s, bill))
        };
        rows.push(check().map_err(|e| bad(&format!("wave sample {i}: {e}")))?);
    }
    report::compare(&rows)
}

pub(super) fn run(cli: &Cli, root: &Path, raw: &[u8], pin: &str) -> Result<ExitCode> {
    let r: wave::Report = serde_json::from_slice(raw)?;
    pinned(
        Path::new(required(cli, "bin")?),
        &r.binary_sha256,
        256 * 1024 * 1024,
    )?;
    let mut result = replay(root, &r)?;
    result["report_sha256"] = json!(pin);
    if cli.json {
        print_json(&result)?;
    } else {
        println!("Verified {} wave histories · {pin}", r.samples.len());
    }
    Ok(ExitCode::SUCCESS)
}
