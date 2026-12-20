//! Non-promoting architecture search with replayable work and counterfactuals.
use crate::{
    GoalError,
    canonical::{is_sha256, sha256_hex},
    discovery::{DesignEntry, DesignNote},
};
use plan::Plan;
use serde_json::{Value, json};

mod acquisition;
pub mod address;
mod audit;
pub mod causal;
pub mod delivery;
pub mod dispatch;
pub mod finite;
pub mod layout;
pub mod lifecycle;
pub mod native;
pub mod online;
pub mod owner;
mod plan;
pub mod research;
mod search;
mod simulation;
#[cfg(test)]
mod tests;
pub mod upstream;
pub mod voter;

type Result<T> = std::result::Result<T, GoalError>;

fn invalid(msg: &str) -> GoalError {
    GoalError::Invalid(msg.into())
}
fn check(ok: bool, msg: &str) -> Result<()> {
    if ok { Ok(()) } else { Err(invalid(msg)) }
}

/// Explicitly published decisions only; never open an ambient private archive.
pub fn bundled() -> Result<Vec<DesignEntry>> {
    macro_rules! notes {
        ($($seq:literal=>$name:literal),*)=>{[$(($seq,include_bytes!(concat!("../../../docs/research/",$name,".json")).as_slice())),*]};
    }
    notes![3=>"renewal-003",15=>"origin-015",18=>"repair-018",26=>"domain-026",
           27=>"capacity-027",28=>"span-028",29=>"frontier-029",60=>"admission-060",61=>"readback-061"]
        .into_iter().map(|(sequence,raw)|{
            let note:DesignNote=serde_json::from_slice(raw)?;
            Ok(DesignEntry{sequence,run_id:format!("bundled-{}",sha256_hex(raw)),note})
        }).collect()
}

fn review_inputs(raw: &[u8], sources: &[u8], history: &[DesignEntry]) -> Result<Value> {
    let index = research::index(sources, history)?;
    check(
        index["sources"].as_array().is_some_and(|s| !s.is_empty()),
        "a review requires primary sources",
    )?;
    Ok(json!({"plan_sha256":sha256_hex(raw),"research":index}))
}

pub fn review(raw: &[u8], sources: &[u8], history: &[DesignEntry]) -> Result<Value> {
    let (p, base, designs) = Plan::parse(raw, sources)?;
    let inputs = review_inputs(raw, sources, history)?;
    let mut report = search::study(&p, &base, &designs, &inputs["research"])?;
    report["plan_sha256"] = inputs["plan_sha256"].clone();
    report["sources_sha256"] = json!(p.sources_sha256);
    report["frontier_sha256"] = json!(p.frontier_sha256);
    report["protocol_sha256"] = json!(p.protocol_sha256);
    report["research"] = inputs["research"].clone();
    report["task"] = json!(p.task);
    report["window"] = json!(p.window);
    report["repair"] = json!(p.repair);
    let gate = crate::qoredb_gate();
    report["unverified_mandatory_checks"] = json!(
        gate.checks
            .iter()
            .filter(|c| c.mandatory)
            .map(|c| &c.id)
            .collect::<Vec<_>>()
    );
    check(
        serde_json::to_vec(&report)?.len() <= 4 << 20,
        "convergence receipt exceeds 4 MiB",
    )?;
    Ok(report)
}

pub fn verify(
    raw: &[u8],
    sources: &[u8],
    history: &[DesignEntry],
    report: &[u8],
    pin: &str,
) -> Result<Value> {
    check(
        is_sha256(pin) && sha256_hex(report) == pin,
        "review digest changed",
    )?;
    let out = review(raw, sources, history)?;
    check(
        serde_json::to_vec(&out)? == report,
        "review transcript does not reproduce",
    )?;
    Ok(out)
}

pub fn explain(
    raw: &[u8],
    sources: &[u8],
    history: &[DesignEntry],
    design: &str,
    scenario: &str,
) -> Result<Value> {
    let (p, base, designs) = Plan::parse(raw, sources)?;
    let inputs = review_inputs(raw, sources, history)?;
    let d = designs
        .into_iter()
        .find(|d| d.id() == design)
        .ok_or_else(|| invalid("unknown candidate"))?;
    let s = p
        .scenarios
        .iter()
        .find(|s| s.id == scenario)
        .ok_or_else(|| invalid("unknown scenario"))?;
    let model = simulation::Model::build(&p, &base, s, d)?;
    let observed = model.run(0, true)?;
    audit::verify(&model, &observed)?;
    let ideal = search::relief(&model, &observed)?;
    let alternatives=(1..=simulation::ALL).map(|mask|{
        let r=model.run(mask,false)?;
        Ok(json!({"ideal":search::names(mask),"remaining":search::names(r.failed),
            "queue_ms":r.peak_queue_ms,"urgent_shortfall":r.urgent_shortfall,"weekly_shortfall":r.weekly_shortfall}))
    }).collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"schema":"qoredb-goals/explain-convergence/v1","qualification_evidence":false,
        "plan_sha256":inputs["plan_sha256"],"research_sha256":inputs["research"]["sources_digest"],
        "history_sha256":inputs["research"]["history_digest"],"design":d,"scenario":s,
        "resource_order":simulation::RESOURCES,"model":serde_json::to_value(model)?,
        "observed_model":serde_json::to_value(&observed)?,"violations":search::names(observed.failed),
        "minimal_ideal_relief":search::minimal(ideal).into_iter().map(search::names).collect::<Vec<_>>(),
        "diagnostic_only":alternatives}),
    )
}
