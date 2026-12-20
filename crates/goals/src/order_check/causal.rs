//! Replay all Complete voters, then compare live transition exports and phase work.
use super::*;
use order::{causal as data, lifecycle as life, wave::Shape};
use qoredb_goals::{canonical::digest_of, convergence::causal::PLAN};
use std::{collections::BTreeSet, os::unix::fs::MetadataExt};

mod evidence;
mod metrics;

pub(super) const INPUTS: &[&str] = &[
    "plan",
    "prices",
    "upstream",
    "owner",
    "layout",
    "lifecycle",
    "native",
    "out",
];
pub(super) const FLAGS: &[&str] = &[
    "plan",
    "prices",
    "upstream",
    "owner",
    "layout",
    "lifecycle",
    "native",
    "bin",
    "work",
    "sha256",
    "stores",
    "out",
];

fn load(root: &Path, r: &data::Report) -> Result<(life::Report, Vec<data::Extra>)> {
    let mut samples = vec![];
    let mut extras = vec![];
    let mut seen = BTreeSet::new();
    for (i, pin) in r.samples.iter().enumerate() {
        let file = root.join(format!("sample-{i:03}.json"));
        let m = file.symlink_metadata()?;
        require(
            m.nlink() == 1 && seen.insert((m.dev(), m.ino())),
            "aliased causal sample",
        )?;
        let raw = pinned(&file, pin, 256 << 10)?;
        let s: data::Sample = serde_json::from_slice(&raw)?;
        require(serde_json::to_vec(&s)? == raw, "noncanonical causal sample")?;
        samples.push(s.history);
        extras.push(s.extra);
    }
    let history = life::Report {
        schema: r.schema.clone(),
        plan_sha256: r.plan_sha256.clone(),
        binary_sha256: r.binary_sha256.clone(),
        qualification: r.qualification.clone(),
        domain: r.domain,
        genesis_sha256: r.genesis_sha256.clone(),
        samples,
    };
    Ok((history, extras))
}

fn check_current(
    s: &life::Sample,
    x: &data::Extra,
    h: &history::waves::Expected,
    config: &Value,
    volumes: &[Option<Value>; 2],
) -> Result<()> {
    let text = order::payload(0, 0, 472);
    let hit = text
        .split_ascii_whitespace()
        .next()
        .ok_or_else(|| bad("missing rank probe"))?;
    let view = json!({"branch":0,"cut":h.pins[24],"policy":0});
    let mut probes = vec![];
    for (i, word) in [hit, "absent-d070"].into_iter().enumerate() {
        let q = json!({"select":"Latest","start":0,"end":255,"text":word});
        let call = json!({"Read":[h.runs[2].tip,0,{"Page":[view,q,null,64]}]});
        let mut hits = vec![];
        for item in s.ranking[2][i]
            .as_array()
            .ok_or_else(|| bad("missing current hits"))?
        {
            let doc = h
                .pages
                .iter()
                .filter_map(Value::as_array)
                .flatten()
                .filter_map(|d| d["changes"].as_array())
                .flatten()
                .find(|doc| {
                    doc["key"] == item[0]
                        && doc["id"]["transaction"] == item[1]
                        && doc["id"]["ordinal"] == item[2]
                })
                .ok_or_else(|| bad("ranked document not in selected history"))?;
            hits.push(json!({"doc":doc,"score":{"numerator":item[3],"denominator":item[4]}}));
        }
        let answer = json!({"Answer":{"Hits":{"view":view,"query":q,"items":hits,"next":null}}});
        probes.push((call, answer, x.starts_ns[i], x.current_ns[i]));
    }
    wire::waves::rank_calls(&x.rank_trace, &s.base.history, h, config, volumes, &probes)
}

fn inspect(root: &Path, stores: &Path, r: &data::Report) -> Result<(Value, Value, Vec<Value>)> {
    let schedule = data::schedule();
    require(
        schedule.len() == 192 && schedule.len() == r.samples.len(),
        "incomplete causal schedule",
    )?;
    let (history, extras) = load(root, r)?;
    let expected = evidence::Expected::build(r.domain)?;
    let mut selected = BTreeSet::new();
    let guarded = history::waves::expected(r.domain, Shape::Guarded)?;
    let reply = history::waves::expected(r.domain, Shape::Reply)?;
    let config =
        json!({"domain":r.domain,"generation":1,"design":"Complete","placement":[10,20,30]});
    let cases = schedule
        .iter()
        .map(|(_, case)| {
            (
                life::Arm {
                    frontier: false,
                    passive: true,
                },
                *case,
            )
        })
        .collect::<Vec<_>>();
    let (rows, physical) = lifecycle::replay(root, stores, &history, &cases, |i, volumes, _| {
        let s = &history.samples[i];
        let x = &extras[i];
        require(x.arm == schedule[i].0, "changed constructor or schedule")?;
        let h = if s.base.case.shape == Shape::Guarded {
            &guarded
        } else {
            &reply
        };
        check_current(s, x, h, &config, volumes)?;
        expected.check(root, i, s, x, &mut selected)
    })?;
    require(
        selected.len() == 288
            && physical["votes"] == 1152
            && physical["seals"] == 1152
            && physical["history_stores"] == 3072
            && physical["history_frames"] == 19392,
        "missing physical causal evidence",
    )?;
    let summary = metrics::summarize(&rows, &history.samples, &extras)?;
    let data=rows.iter().zip(&history.samples).zip(extras).map(|((row,s),x)|{
        json!({"arm":x.arm,"history":row,"builds":x.builds,"current_ns":x.current_ns,"queries":x.queries,
            "voter_phases":s.base.voters.each_ref().map(|v|v.each_ref().map(|a|[a.stage_ns,a.bind_ns,a.activate_ns]))})
    }).collect();
    Ok((summary, physical, data))
}

pub(super) fn run(cli: &Cli, root: &Path, raw: &[u8], pin: &str) -> Result<ExitCode> {
    let r: data::Report = serde_json::from_slice(raw)?;
    require(
        r.schema == data::SCHEMA
            && r.plan_sha256 == sha256_hex(PLAN)
            && r.qualification == "none"
            && is_sha256(&r.genesis_sha256)
            && r.samples.len() == 192
            && serde_json::to_vec(&r)? == raw,
        "invalid causal manifest",
    )?;
    pinned(
        Path::new(required(cli, "bin")?),
        &r.binary_sha256,
        256 << 20,
    )?;
    let stores = cli.flags.get("stores").map_or(root, Path::new);
    let (summary, physical, samples) = inspect(root, stores, &r)?;
    let space = progress::causal_space(cli)?;
    require(
        space["summary"]["admitted"] == true,
        "unfunded or unsafe handoff",
    )?;
    progress::emit(
        cli,
        &json!({"schema":"qoredb-goals/verify-causal/v1","verified":true,
        "plan_sha256":r.plan_sha256,"report_sha256":pin,"binary_sha256":r.binary_sha256,
        "space_sha256":digest_of(&space)?,"native_receipt_sha256":space["native_receipt_sha256"],
        "genesis_sha256":r.genesis_sha256,"domain":r.domain,"summary":summary,"physical":physical,
        "model":space["summary"],"samples":samples,"hardware_verified":false,
        "deployment_authorized":false,"representative":false,"qualification_evidence":false,
        "limits":["The timing run uses one responder pair. Changes of pair are separately modeled and tested.",
            "The existing Complete ledger, proof drain and materialized view remain mandatory. Exported envelopes are not votes.",
            "Current rank probes follow the timed windows. No attestation of clocks, remote service or power-loss safety."]}),
    )
}
