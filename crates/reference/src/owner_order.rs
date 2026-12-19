use crate::{Result, dispatch_order, encode, file_order::pinned, mkdir, sha, write};
use qoredb::quorum::{Completion, Packet, PollPeers, Ticket};
use qoredb_goals::order::{Exchange, dispatch, owner as data};
use qoredb_reference::{backup, local::Local};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn input(root: &Path, pin: &str) -> Result<dispatch::Report> {
    let bytes = pinned(&root.join("report.json"), pin, 4 << 20)?;
    let report: dispatch::Report = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if report.schema != dispatch::SCHEMA
        || report.qualification != "none"
        || report.plan_sha256 != sha(dispatch::PLAN)
        || encode(&report)? != bytes
        || !report
            .samples
            .iter()
            .map(|s| s.case)
            .eq(dispatch::schedule())
    {
        return Err("not a complete D065 input".into());
    }
    Ok(report)
}

pub fn run(source: &Path, pin: &str, root: &Path) -> Result<Value> {
    let io = |e: std::io::Error| e.to_string();
    let dir = source.canonicalize().map_err(io)?;
    let parent = root
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !source.symlink_metadata().map_err(io)?.is_dir()
        || parent.canonicalize().map_err(io)?.starts_with(&dir)
    {
        return Err("use a fresh sibling, not the input trial".into());
    }
    let prior = input(&dir, pin)?;
    let descriptor_bytes = size_of::<(Ticket, Packet)>().max(size_of::<Completion>()) as u64;
    if descriptor_bytes > data::DESCRIPTOR || PollPeers::STACK_BYTES != dispatch::STACK {
        return Err("insufficient owner reservation".into());
    }
    let binary = std::env::current_exe().and_then(fs::read).map_err(io)?;
    mkdir(root)?;
    let mut samples = vec![];
    for case in data::schedule() {
        let s = &prior.samples[case.source];
        let path = dir.join(format!("wave-{:03}.json", case.source));
        let bytes = pinned(&path, &s.history.wire_sha256, 2 << 20)?;
        let calls: Vec<Exchange> = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let observed = dispatch_order::compare(case, &calls, &s.rounds)?;
        if !observed
            .rounds
            .iter()
            .map(|r| &r.probe.frames_sha256)
            .eq(s.probes.iter().map(|r| &r.frames_sha256))
        {
            return Err("changed D065 fan-out".into());
        }
        samples.push(observed);
    }

    let genesis = root.join("genesis");
    let db = Local::create(&genesis, [10, 20, 30])?;
    let (config, head) = (db.config(), db.head().clone());
    drop(db);
    let seed = backup::capture(&genesis, config, &head, &root.join("seed"))?;
    let live = data::live()
        .into_iter()
        .enumerate()
        .map(|(i, c)| dispatch_order::measure(root, &seed, i, c))
        .collect::<Result<Vec<_>>>()?;
    let report = data::Report {
        schema: data::SCHEMA.into(),
        plan_sha256: sha(data::PLAN),
        binary_sha256: sha(&binary),
        dispatch_sha256: pin.into(),
        qualification: "none".into(),
        descriptor_bytes,
        samples,
        live_domain: config.domain.0,
        live_genesis_sha256: seed.sha256,
        live,
    };
    let digest = sha(&encode(&report)?);
    write(&root.join("report.json"), &report)?;
    Ok(
        json!({"schema":report.schema,"sha256":digest,"binary_sha256":report.binary_sha256,
        "plan_sha256":report.plan_sha256,"dispatch_sha256":pin,"samples":report.samples.len(),
        "live_histories":report.live.len(),"qualification":"none"}),
    )
}
