//! Synthesize the additional evidence needed after an external choice.
use super::*;

mod channels;
mod clock;
mod frontier;
mod menu;
mod recovery;
mod transfer;
pub use channels::{Encoding, Loss, distinguish, synthesize};
pub use clock::prices;
pub use frontier::frontier;

pub const PLAN: &[u8] = include_bytes!("../../../../docs/research/choice-plan.json");

type Layout = [Four; 3];

fn validate(inputs: [&[u8]; 8]) -> Result<Value> {
    let p: Value = serde_json::from_slice(PLAN)?;
    let prior = include_bytes!("../../../../docs/research/obligations-075.json");
    let note: Value = serde_json::from_slice(prior)?;
    ensure(
        p["schema"] == "qoredb-goals/choice-plan/v1"
            && p["task"] == note["task"]
            && p["protocol_sha256"]
                == sha256_hex(include_bytes!(
                    "../../../../docs/research/choice-protocol.md"
                ))
            && p["sources_sha256"]
                == sha256_hex(include_bytes!(
                    "../../../../docs/research/choice-sources.md"
                ))
            && p["origin_sha256"]
                == sha256_hex(include_bytes!("../../../../docs/research/origin-015.json"))
            && p["prior_note_sha256"] == sha256_hex(prior)
            && p["prior_plan_sha256"] == sha256_hex(obligations::PLAN)
            && p["prior_plan_sha256"] == note["change"]["plan_sha256"]
            && p["prior_report_sha256"] == note["evidence_sha256"]
            && p["members"] == 3
            && p["losses"] == json!(Loss::ALL)
            && p["payload_states"] == 4
            && p["orders"] == 2
            && p["menu"] == 2
            && p["ready_masks"] == json!([0, 1, 2, 3, 4, 5, 6, 7])
            && p["controls"] == json!(clock::CONTROLS)
            && p["service"] == json!(clock::SERVICE)
            && p["validators"] == 2
            && p["parallel"] == true
            && p["record_bytes"] == 256
            && p["useful_bytes"] == json!([9440, 15104])
            && p["voter_cap"] == 65_536
            && p["contexts"] == 4
            && p["reserve_percent"] == 20
            && p["positions"] == 8
            && p["local_observation_ns"] == 646_641
            && p["qualification_evidence"] == false,
        "changed choice contract",
    )?;
    super::validate(inputs)?;
    Ok(p)
}

pub fn run(inputs: [&[u8]; 8]) -> Result<Value> {
    let p = validate(inputs)?;
    let bound = ideal()?;
    let (channels, stripe) = frontier::solve()?;
    let frozen = digest_of(&channels)?;
    let layout = layout::space(inputs[0], inputs[1], inputs[2])?;
    let service = clock::compare(&layout, inputs[0], stripe)?;
    let transfers = transfer::physical(stripe)?;
    let cuts = recovery::run(stripe)?;
    let menu = menu::run()?;
    let mandatory = crate::qoredb_gate()
        .checks
        .into_iter()
        .filter(|c| c.mandatory)
        .map(|c| c.id)
        .collect::<Vec<_>>();
    ensure(
        mandatory.len() == 49 && frozen == digest_of(&channels)?,
        "changed qualification gate or placement",
    )?;
    let mut report = json!({"schema":"qoredb-goals/choice/v1","plan":p,"plan_sha256":sha256_hex(PLAN),
        "frozen_sha256":frozen,"ideal":bound,"menu":menu,"stripe":stripe,
        "unverified_mandatory_checks":mandatory,"qualification_evidence":false,"promotion":false,
        "hardware_verified":false,"deployment_authorized":false,"representative":false});
    let rows = cuts
        .as_array()
        .ok_or_else(|| GoalError::Invalid("missing recovery cases".into()))?;
    let sum = |key: &str| {
        rows.iter()
            .filter_map(|r| r["counts"][key].as_u64())
            .sum::<u64>()
    };
    let arms = service
        .as_array()
        .ok_or_else(|| GoalError::Invalid("missing prices".into()))?;
    let mut priced = vec![];
    for route in arms {
        for seal in [0, 1] {
            if route["ceilings"][seal]["fits"] == true {
                priced.push(json!([route["name"], seal]));
            }
        }
    }
    report["summary"] = json!({"layouts":channels[0]["layouts"],"payload_bound":channels[1]["frontier"][1]["pointwise"],
        "survivor_cuts":sum("cuts"),"recovered":sum("observed"),"exact_retry":sum("exact_retry"),
        "negative_receipts":sum("negative_receipts"),"altered_retry_refused":sum("mismatches"),
        "nominal_fits":priced,"implementation_admitted":false,"local_eliminated":bound["local_eliminated"]});
    report["frontiers"] = channels;
    report["partial_delivery_cut"] = clock::cut_bound()?;
    report["transfers"] = transfers;
    report["prices"] = service;
    report["recovery"] = cuts;
    ensure(
        serde_json::to_vec(&report)?.len() <= 4 << 20,
        "choice report too large",
    )?;
    Ok(report)
}

pub fn verify(inputs: [&[u8]; 8], raw: &[u8], pin: &str) -> Result<Value> {
    ensure(
        !raw.is_empty() && raw.len() <= 4 << 20 && sha256_hex(raw) == pin,
        "choice digest changed",
    )?;
    let expected = run(inputs)?;
    ensure(
        serde_json::to_vec(&expected)? == raw,
        "choice replay differs",
    )?;
    Ok(expected)
}

/// Grant free preparation and every possible alternative at every site.
pub fn ideal() -> Result<Value> {
    let mut cases = vec![];
    for (route, n) in [("menu", 2), ("fresh", 4), ("ordered_policy_retry", 4)] {
        let same = vec![0; 2 * n];
        let histories = (0..2 * n as u8).collect::<Vec<_>>();
        let names = distinguish(&histories, &[same])?;
        let mut admissible = vec![];
        let mut counterexamples = vec![];
        for votes in 0..8u8 {
            let mut complete = true;
            for pair in [3u8, 5, 6] {
                if votes & pair == 0 {
                    complete = false;
                    counterexamples.push(json!({"new_votes":votes,"survivors":pair,
                        "payload_choices":[0,1],"order_choices":[0,n],"seen":[]}));
                }
            }
            if complete {
                admissible.push(votes);
            }
        }
        ensure(
            admissible == [3, 5, 6, 7] && names == histories,
            "non-distinguishing vote control",
        )?;
        cases.push(
            json!({"route":route,"distinct_ordered_outcomes":names.len(),
            "required_votes":admissible,"collisions":counterexamples}),
        );
    }
    let mut windows = vec![];
    for (label, ns) in [("Reply", 120_832), ("Guarded", 75_520)] {
        let force = 646_641;
        ensure(force > ns, "reopen the observed service")?;
        windows.push(
            json!({"window":label,"budget_ns":ns,"observed_step_ns":force,
            "minimum_serial_forces":1,"miss_even_if_everything_else_free_ns":force-ns}),
        );
    }
    Ok(
        json!({"cases":cases,"windows":windows,"local_eliminated":true,
        "free_preparation":true,"proposed_price":false}),
    )
}

#[test]
fn lower_bound_before_placement() {
    let v = ideal().unwrap();
    assert_eq!(
        v["windows"][0]["miss_even_if_everything_else_free_ns"],
        525_809
    );
    println!("{v}");
}
