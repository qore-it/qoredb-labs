//! Inverse requirements for a common protected service. No device is provisioned here.
use super::*;
use crate::convergence::upstream::custody::{self, Load};

mod capacity;
mod clocks;
mod evidence;
mod funding;
mod handoff;
pub mod intervals;
pub use capacity::{Pressure, pressure};
pub use evidence::{Duty, Observation, screen_panel};
pub use handoff::{interruptions, minimal_covers};

pub const PLAN: &[u8] = include_bytes!("../../../../docs/research/protection-plan.json");
const RATE: u64 = 12_563;
const SLOT: u64 = 31_232;
const TAG: u64 = 512;
const BUDGET: u64 = 800_000_000;
const HANDOFF: u64 = 30_720;
const CLOSE: u64 = 2_048;
const RATES: [Option<u64>; 8] = [
    Some(1),
    Some(2),
    Some(4),
    Some(5),
    Some(8),
    Some(16),
    Some(32),
    None,
];
const LINKS: [u64; 4] = [100, 200, 400, 800];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Path {
    Append,
    Local,
    Detached,
}

impl Path {
    const ALL: [Self; 3] = [Self::Append, Self::Local, Self::Detached];
    fn fanout(self) -> u64 {
        match self {
            Self::Append => 0,
            Self::Local => 1,
            Self::Detached => 3,
        }
    }
    fn endpoint(self) -> u64 {
        match self {
            Self::Append => 0,
            Self::Local => 2,
            Self::Detached => 4,
        }
    }
}

fn num(v: &Value, key: &str) -> Result<u64> {
    v[key]
        .as_u64()
        .ok_or_else(|| GoalError::Invalid(format!("missing protection field {key}")))
}

/// Rebuild both direct D076 controls, then couple their three protected duties.
pub fn prices(layout: &Value, priced: &[u8]) -> Result<Value> {
    let base = choice::prices(layout, priced)?;
    let rows = clocks::inputs(&base[0])?;
    compare(&rows, priced)
}

fn compare(rows: &[Vec<clocks::Row>; 2], priced: &[u8]) -> Result<Value> {
    let mut result = vec![];
    for path in Path::ALL {
        let stock = capacity::Stock::new(path)?;
        let traffic = stock.load();
        let clocks = clocks::sweep(rows, &stock)?;
        let funding = funding::compare(priced, traffic)?;
        result.push(json!({"name":path,"queue":stock.queue,"traffic":traffic,
            "service":stock.device(),"clocks":clocks,"calendar":funding}));
    }
    Ok(Value::Array(result))
}

fn contract(inputs: [&[u8]; 8]) -> Result<Value> {
    let p: Value = serde_json::from_slice(PLAN)?;
    let prior = include_bytes!("../../../../docs/research/choice-076.json");
    let note: Value = serde_json::from_slice(prior)?;
    ensure(
        p["schema"] == "qoredb-goals/protection-plan/v1"
            && p["task"] == note["task"]
            && p["protocol_sha256"]
                == sha256_hex(include_bytes!(
                    "../../../../docs/research/protection-077-protocol.md"
                ))
            && p["sources_sha256"]
                == sha256_hex(include_bytes!(
                    "../../../../docs/research/protection-sources.md"
                ))
            && p["prior_note_sha256"] == sha256_hex(prior)
            && p["prior_plan_sha256"] == sha256_hex(choice::PLAN)
            && p["prior_plan_sha256"] == note["change"]["plan_sha256"]
            && p["prior_report_sha256"] == note["evidence_sha256"]
            && p["calendars_sha256"]
                == sha256_hex(include_bytes!(
                    "../../../../docs/research/convergence-plan.json"
                ))
            && p["native_sha256"]
                == sha256_hex(include_bytes!(
                    "../../../../docs/research/native-protocol.md"
                ))
            && p["fabric_sha256"]
                == sha256_hex(include_bytes!(
                    "../../../../docs/research/upstream-plan.json"
                ))
            && p["architectures"] == json!(Path::ALL)
            && p["service_bytes_ns"] == json!(RATES)
            && p["extra_links_gbps"] == json!(LINKS)
            && p["members"] == 3
            && p["max_positions"] == 8
            && p["contexts"] == 4
            && p["reserve_percent"] == 20
            && p["decisions_s"] == RATE
            && p["handoff_bytes"] == HANDOFF
            && p["vote_bytes"] == json!([24576, 28672])
            && p["seal_bytes"] == CLOSE
            && p["seal_period"] == 3
            && p["queue_tag_bytes"] == TAG
            && p["stall_seconds"] == json!([60, 120])
            && p["recover_seconds"] == 900
            && p["device_gb"] == json!([8, 16])
            && p["evidence_complete"] == false
            && p["qualification_evidence"] == false,
        "changed physical envelope",
    )?;
    super::validate(inputs)?;
    Ok(p)
}

fn summary(prices: &Value, cuts: &Value) -> Result<Value> {
    let mut paths = vec![];
    let mut profiles = 0;
    for (i, path) in Path::ALL.into_iter().enumerate() {
        let arm = &prices[i];
        let grid = arm["clocks"]
            .as_array()
            .ok_or_else(|| GoalError::Invalid("missing prices".into()))?;
        let calendar = &arm["calendar"];
        let shared = calendar["shared"]["at_300"]["fits"] == true;
        let separated = calendar["fully_separate"]["at_300"]["fits"] == true;
        let mut common = 0;
        let mut conditional = 0;
        let mut ideal = None;
        let mut best = None;
        for point in grid {
            ensure(point["at_16000"] == false, "reopen common 16 us profile")?;
            profiles += 1;
            let Some(t) = point["limit_ns"].as_u64() else {
                continue;
            };
            let separate = point["requires_full_separation"] == true;
            if !separate && shared || separated {
                if point["rate"].is_null() {
                    ideal = ideal.max(Some(t));
                } else {
                    conditional += 1;
                    common += usize::from(!separate && shared);
                    best = best.max(Some(t));
                }
            }
        }
        paths.push(
            json!({"path":path,"profiles":grid.len(),"shared_finite":common,
            "conditional_finite":conditional,"ideal_start_ns":ideal,"best_finite_start_ns":best,
            "shared_first_pct":calendar["shared"]["point"]["first_pct"],
            "minimum_dedicated_pct":calendar["minimum_dedicated_pct"],
            "queue_bytes_per_endpoint":arm["queue"]["bytes"],
            "survivor_cuts":cuts["paths"][i]["observations"]["cuts"]}),
        );
    }
    ensure(profiles == 96, "missing service profile")?;
    Ok(
        json!({"profiles":profiles,"paths":paths,"uniform_16us_fits":0,"matched_physical_panels":0,
        "implementation_admitted":false,"training_admitted":false}),
    )
}

pub fn run(inputs: [&[u8]; 8]) -> Result<Value> {
    let plan = contract(inputs)?;
    let layout = layout::space(inputs[0], inputs[1], inputs[2])?;
    let base = choice::prices(&layout, inputs[0])?;
    let rows = clocks::inputs(&base[0])?;
    let cuts = interruptions()?;
    let frozen = digest_of(&(&plan, &cuts))?;
    let hardware = evidence::requirements(&rows)?;
    let prices = compare(&rows, inputs[0])?;
    let stats = summary(&prices, &cuts)?;
    let mandatory = crate::qoredb_gate()
        .checks
        .into_iter()
        .filter(|c| c.mandatory)
        .map(|c| c.id)
        .collect::<Vec<_>>();
    ensure(
        mandatory.len() == 49 && digest_of(&(&plan, &cuts))? == frozen,
        "changed gate or custody cuts",
    )?;
    let mut report = json!({"schema":"qoredb-goals/protection/v1","plan":plan,"plan_sha256":sha256_hex(PLAN),
        "control_sha256":digest_of(&base[0])?,"frozen_sha256":frozen,"summary":stats,
        "unverified_mandatory_checks":mandatory,"qualification_evidence":false,"promotion":false,
        "hardware_verified":false,"deployment_authorized":false,"representative":false});
    report["handoff"] = cuts;
    report["evidence"] = hardware;
    report["prices"] = prices;
    ensure(
        serde_json::to_vec(&report)?.len() <= 4 << 20,
        "protection report too large",
    )?;
    Ok(report)
}

pub fn verify(inputs: [&[u8]; 8], raw: &[u8], pin: &str) -> Result<Value> {
    ensure(
        !raw.is_empty() && raw.len() <= 4 << 20 && sha256_hex(raw) == pin,
        "protection digest changed",
    )?;
    let report = run(inputs)?;
    ensure(
        serde_json::to_vec(&report)? == raw,
        "protection replay differs",
    )?;
    Ok(report)
}
