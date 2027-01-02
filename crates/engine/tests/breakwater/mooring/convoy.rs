//! Independent release panel audit for the four-range Convoy comparison.
#[path = "convoy/evidence.rs"]
pub(super) mod evidence;
#[path = "convoy/feed.rs"]
pub(super) mod feed;
#[path = "convoy/ledger.rs"]
pub(super) mod ledger;
#[path = "convoy/model.rs"]
pub(super) mod model;
#[path = "convoy/schedule.rs"]
mod schedule;
#[cfg(test)]
#[path = "convoy/tests.rs"]
mod tests;
#[path = "convoy/verdict.rs"]
pub(super) mod verdict;
use super::{protocol, scratch};
use serde_json::{Value, json};

const PLAN: &[u8] = include_bytes!("../../../../../docs/research/convoy-protocol.md");
pub(super) const CHECKED: usize = 2;
pub(super) const ORDER: [(&str, bool); 8] = [
    ("One", false),
    ("Four", false),
    ("Four", true),
    ("One", true),
    ("One", true),
    ("Four", true),
    ("Four", false),
    ("One", false),
];
pub(super) type ResolveMark = (u64, u64, u64, u64, [[u64; 2]; 4]);

pub(super) struct Panel {
    pub prefix: &'static str,
    pub order: [(&'static str, bool); 8],
    pub mirrored: Option<fn(&std::path::Path, &Value) -> Value>,
}

const PANEL: Panel = Panel {
    prefix: "convoy",
    order: ORDER,
    mirrored: None,
};

pub(super) fn number(value: &Value, field: &str) -> u64 {
    value[field]
        .as_u64()
        .unwrap_or_else(|| panic!("missing or non-numeric {field}: {value}"))
}

pub(super) fn audit() {
    let dir = scratch::directory();
    let plan = protocol(PLAN);
    let base = scratch::load(&dir, "base.json");
    let genesis = scratch::load(&dir, "genesis.json");
    assert_eq!(base["store"]["store_id"], genesis["store_id"]);
    assert_eq!(number(&base["store"], "head"), scratch::COUNT);
    assert_eq!(number(&base["store"], "events"), scratch::COUNT * 4);
    assert_eq!(
        number(&base["store"], "logical_payload_bytes"),
        scratch::BYTES
    );
    assert!(!dir.join("source").exists());
    let mut data = Vec::with_capacity(8);
    for i in 0..8 {
        let row = scratch::load(&dir, &format!("convoy-{i}.json"));
        ledger::verify(&dir, i, &plan, &base, &row, &PANEL);
        data.push(evidence::verify(&dir, i, &plan, row, &PANEL));
    }
    let stats: Vec<_> = data.iter().map(verdict::analyze_arm).collect();
    let assessment = verdict::assessment(&plan, &data, &stats);
    let (info, status) = feed::audit(&dir, &data[CHECKED]);
    assert_eq!(info.head, 27_112);
    assert_eq!(info.events, 104_224);
    assert_eq!(
        info.logical_payload_bytes,
        scratch::BYTES + model::expected_changed_bytes()
    );
    scratch::record(&dir, "convoy-assessment.json", &assessment);
    let arms: Vec<Value> = assessment["arms"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arm| {
            json!({
                "index":arm["index"],"variant":arm["variant"],"busy":arm["busy"],
                "median_resolve_ns":arm["worker"]["median_resolve_ns"],
                "median_resolve_independent_ns":arm["worker"]["median_resolve_independent_ns"],
                "overlap_blocks":arm["worker"]["overlap_blocks"],
                "service_ns":arm["worker"]["service_ns"],
                "independent_service_ns":arm["worker"]["classes"][0]["cohort_service_ns"],
                "scheduled_p99_ns":arm["worker"]["scheduled_p99_ns"],
                "exact_peak_callers":arm["worker"]["exact_peak_callers"],
                "optimistic_peak_callers":arm["worker"]["optimistic_peak_callers"],
                "exact_busy_excess_ns":arm["worker"]["exact_busy_excess_ns"],
                "optimistic_busy_excess_ns":arm["worker"]["optimistic_busy_excess_ns"],
                "accepted_cohort_writes":arm["writes"]["accepted_cohort_writes"],
                "rejected_cohort_conflicts":arm["writes"]["rejected_cohort_conflicts"],
                "additional_writes":arm["writes"]["additional_writes"],
                "timely_useful_writes":arm["writes"]["timely_useful_writes"],
                "timely_useful_bytes":arm["writes"]["timely_useful_bytes"],
                "operating_gate":arm["gates"]["operating_gate"]
            })
        })
        .collect();
    println!("Convoy arms: {}", json!(arms));
    println!("Convoy pairs: {}", assessment["pairs"]);
    let marker = json!({
        "schema":"qoredb-labs/convoy-scale/v1","protocol_sha256":plan,
        "synthetic":true,"hardware_timing":false,"promotion":false,
        "qualification_evidence":false,"deployment_authorized":false,
        "base_logical":scratch::BYTES,"verified_logical":info.logical_payload_bytes,
        "head":info.head,"events":info.events,"protected_arms":8,"checked_arm":CHECKED,
        "acknowledged":status.acknowledged,"pending":status.pending_through
    });
    scratch::record(&dir, "convoy-audit.json", &marker);
    println!("\nQOREDB_CONVOY_SCALE {marker}");
}
