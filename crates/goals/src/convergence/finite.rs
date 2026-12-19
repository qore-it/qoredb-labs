//! D063, finite prices over the checked indexed outcomes and D062 workloads.
use super::{
    Result, check, invalid,
    plan::{Authority, Design, Plan, Serving, Terms},
    simulation,
};
use crate::{
    canonical::{is_sha256, sha256_hex},
    discovery::DesignNote,
    frontier_space,
};
use evidence::{Document, Inputs};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod cold;
mod diagnostics;
pub mod evidence;
mod hot;
mod rank;
pub(super) mod reprice;
#[cfg(test)]
mod tests;

const PREVIOUS: &[u8] = include_bytes!("../../../../docs/research/convergence-plan.json");
const SOURCES: &[u8] = include_bytes!("../../../../docs/research/convergence-sources.json");
const NOTE: &[u8] = include_bytes!("../../../../docs/research/convergence-062.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/finite-protocol.md");
const CAPTURE: &[u8] = include_bytes!("../../../../docs/research/finite-inputs.json");
const DOCUMENTS: &str = "d2c7a1f484f98fed62dc9d225ac6bf643e12fbf576b44c8368775e126e4a9a8e";
pub const SCHEMA: &str = "qoredb-goals/finite-prices/v1";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Prices {
    schema: String,
    qualification_evidence: bool,
    protocol_sha256: String,
    inputs_sha256: String,
    convergence_sha256: String,
    links_gbps: Vec<u64>,
    lanes: Vec<u64>,
    max_owners_per_2pb: u64,
    max_capacity_pct: u64,
    client_turn_ns: u64,
    read_ns: u64,
    probe_device_ns: u64,
}

impl Prices {
    fn parse(raw: &[u8], inputs: &[u8]) -> Result<Self> {
        check(
            raw.len() <= 65536 && inputs.len() <= 65536,
            "oversized price input",
        )?;
        let p: Self = serde_json::from_slice(raw)?;
        check(
            p.schema == "qoredb-goals/finite-plan/v1"
                && !p.qualification_evidence
                && p.protocol_sha256 == sha256_hex(PROTOCOL)
                && is_sha256(&p.convergence_sha256)
                && p.inputs_sha256 == sha256_hex(inputs),
            "wrong finite plan or input digest",
        )?;
        let menu = |x: &[u64], max: u64| {
            x.len() <= 8
                && !x.is_empty()
                && x.iter().all(|n| (1..=max).contains(n))
                && x.windows(2).all(|v| v[0] < v[1])
        };
        check(
            menu(&p.links_gbps, 400)
                && p.links_gbps.contains(&10)
                && menu(&p.lanes, 32)
                && p.lanes[0] == 1
                && (1..=16).contains(&p.max_owners_per_2pb)
                && (100..=400).contains(&p.max_capacity_pct)
                && (1..=1_000_000).contains(&p.client_turn_ns)
                && (1..=1_000_000).contains(&p.read_ns)
                && (1..=1_000_000).contains(&p.probe_device_ns)
                && p.max_owners_per_2pb as usize * p.lanes.len() <= 64,
            "invalid finite price bounds or missing control",
        )?;
        Ok(p)
    }
}

fn control(expected: &str) -> Result<(Plan, frontier_space::Plan, Vec<Design>, Value)> {
    let earlier = super::review(PREVIOUS, SOURCES, &super::bundled()?)?;
    let bytes = serde_json::to_vec(&earlier)?;
    let note: DesignNote = serde_json::from_slice(NOTE)?;
    note.check_inputs(PREVIOUS, &bytes)?;
    check(
        expected == note.evidence_sha256,
        "wrong D062 control receipt",
    )?;
    let (plan, base, mut designs) = Plan::parse(PREVIOUS, SOURCES)?;
    designs.retain(|d| {
        d.authority == Authority::Indexed
            && d.serving != Serving::Twin
            && matches!(d.eighths, 0 | 8)
    });
    let original = earlier["scenarios"]
        .as_array()
        .ok_or_else(|| invalid("missing controls"))?
        .iter()
        .map(|x| json!([x["scenario"]["id"], x["model_survivors"]]))
        .collect::<Vec<_>>();
    Ok((
        plan,
        base,
        designs,
        json!({"sha256":expected,"joint":earlier["joint_model_survivors"],
        "original_grid":earlier["designs"],"scenarios":original,"joint_ideal":earlier["joint_minimal_ideal"]}),
    ))
}

pub fn study(raw: &[u8], source: &[u8], docs: &[Vec<Document>]) -> Result<Value> {
    let prices = Prices::parse(raw, source)?;
    check(source == CAPTURE, "not the frozen D047/D048 capture")?;
    let inputs: Inputs = serde_json::from_slice(source)?;
    inputs.validate(docs)?;
    check(
        crate::canonical::digest_of(&docs)? == DOCUMENTS,
        "committed documents changed",
    )?;
    let (plan, base, designs, prior) = control(&prices.convergence_sha256)?;
    let (counts, search) = rank::probe(&inputs, docs)?;
    let guarded = inputs
        .windows
        .iter()
        .enumerate()
        .filter(|(_, w)| w.shape == "Guarded" && w.ordinal > 0)
        .map(|(i, w)| {
            let n = &counts[i];
            frontier_space::Workload {
                bytes: w.useful_bytes.into(),
                versions: docs[i].len() as u128,
                postings: n.postings.into(),
                vocabulary: n.vocabulary.into(),
                literal_bytes: n.literals.into(),
            }
        })
        .collect::<Vec<_>>();
    check(
        guarded.len() == 2
            && guarded.iter().all(|x| {
                x.bytes == 9440
                    && x.versions == 20
                    && x.postings == guarded[0].postings
                    && x.vocabulary == guarded[0].vocabulary
                    && x.literal_bytes == guarded[0].literal_bytes
            }),
        "divergent Guarded term calibration",
    )?;
    let mut pressure = base.clone();
    pressure.workload = guarded[0].clone();
    let workloads = [base, pressure];
    check(designs.len() == 60, "unexpected indexed design grid")?;
    let mut clocks = vec![];
    let mut candidates = vec![];
    let mut bounds = vec![];
    for d in designs {
        let idx = match clocks
            .iter()
            .position(|x: &hot::Profile| x.serving == d.serving && x.terms == d.terms)
        {
            Some(i) => i,
            None => {
                clocks.push(hot::profile(
                    &plan, &prices, &inputs, &counts, &workloads, d,
                )?);
                clocks.len() - 1
            }
        };
        let clock = &clocks[idx];
        let candidate = cold::solve(&plan, &prices, &workloads, clock, idx, d)?;
        reprice::verify(&plan, &prices, &workloads, clock, d, &candidate)?;
        bounds.push(diagnostics::explain(
            &plan, &prices, &workloads, clock, d, &candidate,
        )?);
        candidates.push(candidate);
    }
    let summary = cold::summarize(&candidates, &clocks, &prices);
    reprice::frontiers(&prices, &candidates, &clocks, &summary)?;
    let out = json!({"schema":SCHEMA,"qualification_evidence":false,"representative":false,
    "hardware_verified":false,"deployment_authorized":false,"plan_sha256":sha256_hex(raw),"plan":prices,
    "source":inputs,"control":prior,"summary":summary,"rank":search,"terms":counts,
    "calibrations":[workloads[0].workload,workloads[1].workload],"scenarios":plan.scenarios,
    "limits":simulation::LEVERS,"clocks":clocks,"candidates":candidates,
    "diagnostics":bounds,
    "limitations":[
        "Projected service over deterministic generated records, not a protected device or an implemented multi-PB deployment.",
        "Both term distributions and all seven operating rows must fit one price. Separate links and coalesced views are sensitivities.",
        "One unavailable voter. Both surviving votes, application, read barriers and every caller dependency remain required.",
        "Rank fallback is a bounded functional check. Full-scale search, catch-up stability, cost and independence remain unproved."
    ]});
    check(
        serde_json::to_vec(&out)?.len() <= 4 << 20,
        "finite receipt exceeds 4 MiB",
    )?;
    Ok(out)
}
