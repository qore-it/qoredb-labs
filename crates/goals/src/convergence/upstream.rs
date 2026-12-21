//! D064: price the paths followed by repair bytes and by dependent callers.
use super::{
    Result, check, invalid,
    plan::{Authority, Design, Placement, Plan, Repair, Serving},
    simulation,
};
use crate::{canonical::sha256_hex, discovery::DesignNote, frontier_space};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod clock;
mod conservation;
pub(crate) mod lifecycle;
pub use lifecycle::custody;
pub(crate) mod owner;
mod ports;
pub mod relay;
mod sweep;
mod traffic;

const PRIOR: &[u8] = include_bytes!("../../../../docs/research/finite-plan.json");
const NOTE: &[u8] = include_bytes!("../../../../docs/research/finite-063.json");
const FROZEN: &[u8] = include_bytes!("../../../../docs/research/upstream-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/upstream-protocol.md");
const OLD: &[u8] = include_bytes!("../../../../docs/research/convergence-plan.json");
const SOURCES: &[u8] = include_bytes!("../../../../docs/research/convergence-sources.json");

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Plan64 {
    schema: String,
    task: crate::TaskKey,
    qualification_evidence: bool,
    protocol_sha256: String,
    prices_sha256: String,
    links_gbps: Vec<u64>,
    helper_gbps: u64,
    fabric_gbps: u64,
    narrow_gbps: u64,
    compute_bps: u64,
    stress_bps: u64,
    retry_every: u64,
    lanes: Vec<u64>,
    max_owners_per_2pb: u64,
    max_capacity_pct: u64,
    probe_device_ns: u64,
}

fn base() -> Result<(Plan, frontier_space::Plan, Vec<Design>)> {
    Plan::parse(OLD, SOURCES)
}

fn inputs(raw: &[u8], receipt: &[u8]) -> Result<(Plan64, Value)> {
    check(
        raw == FROZEN && receipt.len() <= 4 << 20,
        "not the frozen upstream comparison",
    )?;
    let p: Plan64 = serde_json::from_slice(raw)?;
    let note: DesignNote = serde_json::from_slice(NOTE)?;
    note.check_inputs(PRIOR, receipt)?;
    check(
        p.schema == "qoredb-goals/upstream-plan/v1"
            && !p.qualification_evidence
            && p.task == note.task
            && p.protocol_sha256 == sha256_hex(PROTOCOL)
            && p.prices_sha256 == note.evidence_sha256,
        "invalid D064 control or protocol",
    )?;
    let prior: Value = serde_json::from_slice(receipt)?;
    let prev = &prior["plan"];
    check(
        prior["schema"] == super::finite::SCHEMA
            && prior["qualification_evidence"] == false
            && prior["plan_sha256"] == note.change.plan_sha256
            && prev["links_gbps"] == json!(p.links_gbps)
            && prev["lanes"] == json!(p.lanes)
            && prev["max_owners_per_2pb"] == p.max_owners_per_2pb
            && prev["max_capacity_pct"] == p.max_capacity_pct
            && prev["probe_device_ns"] == p.probe_device_ns,
        "changed D063 service menu",
    )?;
    Ok((p, prior))
}

fn workloads(
    plan: &Plan,
    b: &frontier_space::Plan,
    d: Design,
    prior: &Value,
) -> Result<Vec<frontier_space::Card>> {
    let mut pressure = b.clone();
    pressure.workload = serde_json::from_value(prior["calibrations"][1].clone())?;
    check(
        prior["scenarios"] == json!(plan.scenarios)
            && prior["calibrations"][0] == json!(b.workload)
            && pressure.workload.bytes == 9440
            && pressure.workload.postings == 600,
        "missing calibration or workload",
    )?;
    plan.scenarios
        .iter()
        .map(|s| {
            let context = frontier_space::Scenario {
                pb: s.pb.into(),
                small: s.small.into(),
                private: true,
                placement: frontier_space::Placement::Array8,
                helper_pct: s.helper_pct.into(),
            };
            let a = b.price(context, d.frontier());
            let later = pressure.price(context, d.frontier());
            check(
                a == later && a.card.full_terms == 0,
                "scan bill depends on term pressure",
            )?;
            Ok(a.card)
        })
        .collect()
}

pub fn study(raw: &[u8], receipt: &[u8]) -> Result<Value> {
    let (p, prior) = inputs(raw, receipt)?;
    let (plan, b, mut designs) = base()?;
    designs.retain(|d| {
        d.placement == Placement::Array8
            && d.authority == Authority::Indexed
            && d.repair == Repair::Unit
            && d.serving == Serving::Scan
    });
    check(
        designs.len() == 2 && plan.scenarios.len() == 7,
        "changed control designs",
    )?;
    let (clocks, order) = clock::clocks(&p, &prior)?;
    let cards = workloads(&plan, &b, designs[0], &prior)?;
    let services = ports::services(&p);
    let mut forecasts = vec![];
    let mut reports = vec![];
    for route in traffic::Route::ALL {
        let graph = route.graph();
        let traffic = cards
            .iter()
            .map(|card| {
                let t = graph.traffic(card, &p)?;
                conservation::check_traffic(&graph, card, &p, &t)?;
                Ok(t)
            })
            .collect::<Result<Vec<_>>>()?;
        let market = sweep::Market {
            p: &p,
            plan: &plan,
            base: &b,
            order,
            graph: &graph,
            traffic: &traffic,
            services: &services,
        };
        for &d in &designs {
            reports.push(market.search(d)?);
        }
        forecasts.push(json!({"route":route.key(),"cycle":graph,"traffic":traffic}));
    }
    let summary = sweep::summarize(&reports, &services, &clocks)?;
    let out = json!({
        "schema":"qoredb-goals/upstream-study/v1","plan_sha256":sha256_hex(raw),"plan":p,
        "qualification_evidence":false,"hardware_verified":false,"representative":false,
        "deployment_authorized":false,"control":prior["summary"],"scenarios":plan.scenarios,
        "terms":prior["calibrations"],"ordering_bps":order,"clocks":clocks,
        "services":services,"routes":forecasts,"prices":reports,"summary":summary,
        "limits":[
            "Projected rates, not purchased capacity, power-cut evidence or a deployment.",
            "Recorded scalar callers earn zero shared rounds. Submitted cohorts change the arrival contract.",
            "Scan prices agree across the two term distributions; representativeness and full-scale search remain unproved.",
            "An upstream helper must be independently authorized for the source, operation and destination."
        ]
    });
    check(
        serde_json::to_vec(&out)?.len() <= 4 << 20,
        "oversized upstream study",
    )?;
    Ok(out)
}

#[test]
fn arbitrary_receipt_or_repriced_policy_has_no_authority() {
    assert!(inputs(FROZEN, b"{}").is_err());
    let mut p: Value = serde_json::from_slice(FROZEN).unwrap();
    p["retry_every"] = json!(0);
    assert!(inputs(&serde_json::to_vec(&p).unwrap(), b"{}").is_err());
    let p: Plan64 = serde_json::from_slice(FROZEN).unwrap();
    assert_eq!(p.protocol_sha256, sha256_hex(PROTOCOL));
}
