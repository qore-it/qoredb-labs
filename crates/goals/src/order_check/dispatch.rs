//! Verify the single generated run; the price receipts are independently pinned.
use super::*;
use order::dispatch::{self as evidence, Arm, Case};
use order::wave::Shape;
use qoredb_goals::{canonical::digest_of, convergence::voter};
use serde::Serialize;

pub(super) mod audit;
mod cost;

fn space(cli: &Cli) -> Result<Value> {
    pinned(
        Path::new(required(cli, "plan")?),
        &sha256_hex(evidence::PLAN),
        65536,
    )?;
    let p: Value = serde_json::from_slice(evidence::PLAN)?;
    let load = |key: &str, digest: &str| {
        pinned(
            Path::new(required(cli, key)?),
            p[digest].as_str().ok_or_else(|| bad("missing prior pin"))?,
            4 << 20,
        )
    };
    require(
        p["protocol_sha256"] == sha256_hex(evidence::PROTOCOL),
        "dispatch protocol changed",
    )?;
    voter::space(
        &load("prices", "prices_sha256")?,
        &load("upstream", "upstream_sha256")?,
    )
}

fn mode(c: Case) -> &'static str {
    match (c.shape, c.pending) {
        (Shape::Guarded, false) => "guarded",
        (Shape::Reply, false) => "reply",
        (Shape::Reply, true) => "pending",
        _ => unreachable!(),
    }
}

#[derive(Serialize)]
struct Trial {
    mode: &'static str,
    arm: Arm,
    repeat: u8,
    records: [String; 3],
    fanouts_sha256: String,
    setup_ns: u64,
    election_ns: u64,
    early_inputs_ns: u64,
    through_drain_ns: u64,
    process_cpu_ns: u64,
    live_cpu_lanes_at_target: u64,
    reopen_ns: u64,
    probe_setup_ns: u64,
    probe_wall_ns: u64,
    windows: Vec<cost::Row>,
}

fn inspect(root: &Path, report: &evidence::Report, space: &Value) -> Result<Vec<Trial>> {
    let cases = evidence::schedule();
    require(
        report.schema == evidence::SCHEMA
            && report.qualification == "none"
            && report.plan_sha256 == sha256_hex(evidence::PLAN)
            && is_sha256(&report.genesis_sha256)
            && cases.len() == report.samples.len(),
        "wrong dispatch run or incomplete schedule",
    )?;
    let mut volumes = [None, None];
    let mut samples = Vec::new();
    for (i, (s, case)) in report.samples.iter().zip(cases).enumerate() {
        require(s.case == case, "changed dispatch order, arm or workload")?;
        let windows = audit::check(root, i, s, report.domain, &mut volumes)?;
        let h = &s.history;
        let mut from = h.start_ns;
        let mut observed = Vec::new();
        for (g, window) in windows.into_iter().enumerate() {
            let step = &h.steps[g];
            observed.push(cost::row(space, case, g, window, step, from)?);
            from = step.end_ns;
        }
        let total = observed.iter().map(|w| w.budget_ns).sum::<u64>();
        let signature = digest_of(
            &s.probes
                .iter()
                .map(|q| &q.frames_sha256)
                .collect::<Vec<_>>(),
        )?;
        let sample = Trial {
            mode: mode(case),
            arm: case.arm,
            repeat: case.repeat,
            records: s.records.clone(),
            fanouts_sha256: signature,
            setup_ns: s.ready_ns - s.launch_ns,
            election_ns: s.elected_ns - s.ready_ns,
            early_inputs_ns: h.start_ns - s.elected_ns,
            through_drain_ns: h.drained_ns - h.start_ns,
            process_cpu_ns: s.cpu_ns,
            live_cpu_lanes_at_target: s.cpu_ns.div_ceil(total),
            reopen_ns: h.reopen_ns,
            probe_setup_ns: s.replay_ready_ns - s.replay_begin_ns,
            probe_wall_ns: s.replay_end_ns - s.replay_ready_ns,
            windows: observed,
        };
        if i % 2 == 1 {
            let first: &Trial = &samples[i - 1];
            require(
                sample.records == first.records
                    && sample.fanouts_sha256 == first.fanouts_sha256
                    && sample.mode == first.mode
                    && sample.arm != first.arm
                    && sample.repeat == first.repeat,
                "changed requests or answers across matched dispatch arms",
            )?;
        }
        samples.push(sample);
    }
    Ok(samples)
}

pub(super) fn verify(cli: &Cli, space: &Value) -> Result<Value> {
    let root = Path::new(required(cli, "work")?);
    require(
        root.symlink_metadata()?.is_dir(),
        "invalid dispatch evidence directory",
    )?;
    let pin = required(cli, "sha256")?;
    let raw = pinned(&root.join("report.json"), pin, 4 << 20)?;
    let report: evidence::Report = serde_json::from_slice(&raw)?;
    pinned(
        Path::new(required(cli, "bin")?),
        &report.binary_sha256,
        256 << 20,
    )?;
    require(
        serde_json::to_vec(&report)? == raw,
        "noncanonical dispatch report",
    )?;
    let samples = inspect(root, &report, space)?;
    let summary = cost::compare(&samples)?;
    Ok(
        json!({"schema":"qoredb-goals/verify-dispatch/v1","report_sha256":pin,
        "binary_sha256":report.binary_sha256,"plan_sha256":report.plan_sha256,
        "space_sha256":digest_of(space)?,"domain":report.domain,"genesis_sha256":report.genesis_sha256,
        "verified":true,"qualification_evidence":false,"representative":false,
        "hardware_verified":false,"deployment_authorized":false,
        "summary":summary,"samples":samples,
        "limits":[
            "Matched local Complete voters, one peer unavailable. No inference of power-cut safety, real flight or independent hardware.",
            "Only live histories make decisions. Prepared job costs exclude decoding, startup, local reads, voter work and storage.",
            "An isolated measured span is not a hardware lower bound or an additive decomposition of the live measurement.",
            "Wire and caller prices use the inherited D063 planning rows. Process CPU is an observed demand, not a purchased resource."
        ]}),
    )
}

pub(super) fn live_owner(root: &Path, report: &order::owner::Report) -> Result<Vec<Value>> {
    let cases = order::owner::live();
    require(
        report.live.len() == cases.len() && is_sha256(&report.live_genesis_sha256),
        "incomplete live checks",
    )?;
    let mut volumes = [None, None];
    let mut out = vec![];
    for (i, (s, c)) in report.live.iter().zip(cases).enumerate() {
        require(s.case == c, "wrong live owner arm or shape")?;
        let windows = audit::check(root, i, s, report.live_domain, &mut volumes)?;
        let mut from = s.history.start_ns;
        let mut costs = vec![];
        for (w, step) in windows.iter().zip(&s.history.steps) {
            let ns = step.end_ns - from;
            costs.push(
                json!({"rounds":w.rounds,"framed_bytes":w.bytes,"budget_ns":8*w.useful,
                "through_ack_ns":step.ack_ns-from,"complete_ns":ns,"live_fit":ns<=8*w.useful,
                "phases":w.phases}),
            );
            from = step.end_ns;
        }
        out.push(json!({"case":c,"records":s.records,"head":s.history.reopened_head,
            "prefixes":s.history.cuts.len(),"retry_positions":s.history.steps.len()*order::wave::WIDTH,
            "process_cpu_ns":s.cpu_ns,"start_ns":s.ready_ns-s.launch_ns,"windows":costs}));
    }
    require(
        report.live[1].records == report.live[2].records
            && report.live[1].history.cuts == report.live[2].history.cuts
            && report.live[1].history.retry == report.live[2].history.retry,
        "pending owner changed the selected history",
    )?;
    Ok(out)
}

pub(super) fn run(cli: &Cli) -> Result<ExitCode> {
    let space = space(cli)?;
    let out = if cli.command == "verify-dispatch" {
        verify(cli, &space)?
    } else {
        space
    };
    let bytes = serde_json::to_vec(&out)?;
    require(bytes.len() <= 4 << 20, "oversized dispatch result")?;
    if let Some(path) = cli.flags.get("out") {
        use std::io::Write;
        let mut file = fs::File::create_new(path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
    }
    if cli.json && !cli.flags.contains_key("out") {
        print_json(&out)?;
    } else {
        let summary = if let Some(value) = out.get("summary") {
            value.clone()
        } else {
            let cases = out["clocks"]["scenarios"]
                .as_array()
                .ok_or_else(|| bad("missing clock cases"))?;
            json!({"links":cases.iter().map(|c|&c["upstream_clock"]).collect::<Vec<_>>(),
                "reserved_bytes":out["additional_reserved_bytes"],"extra_cpu_contexts":out["additional_cpu_contexts"]})
        };
        let short = json!({"schema":out["schema"],"verified":out["verified"]==true,"sha256":sha256_hex(&bytes),
            "summary":summary,"plan_sha256":out["plan_sha256"],"qualification_evidence":false});
        if cli.json {
            print_json(&short)?;
        } else {
            println!("{}", serde_json::to_string_pretty(&short)?);
        }
    }
    Ok(ExitCode::SUCCESS)
}
