//! Independent D077 numerical oracle for protected completion, queues and device gates.
use super::inputs;
use serde_json::Value;
use std::sync::OnceLock;

#[path = "protection/checks.rs"]
mod checks;
#[path = "protection/device.rs"]
mod device;
#[path = "protection/model.rs"]
mod model;
#[path = "protection/oracle.rs"]
mod oracle;
#[path = "protection/plan.rs"]
mod plan;

struct Fixture {
    d076: Value,
    actual: Value,
    surface: model::Surface,
}

fn fixture() -> &'static Fixture {
    static CACHE: OnceLock<Fixture> = OnceLock::new();
    CACHE.get_or_init(|| {
        let input = inputs();
        let d076 = qoredb_goals::tournament::choice::prices(&input.layout, &input.priced).unwrap();
        let actual =
            qoredb_goals::tournament::protection::prices(&input.layout, &input.priced).unwrap();
        let surface = model::build(&d076, plan::Plan::load());
        Fixture {
            d076,
            actual,
            surface,
        }
    })
}

#[test]
fn protection_traffic_queue_and_all_96_clocks_match_oracle() {
    let fixture = fixture();
    oracle::assert_matches(&fixture.actual, &fixture.surface);
}

#[test]
fn protection_limits_witness_failing_neighbor_and_free_device() {
    let fixture = fixture();
    checks::assert_witnesses(&fixture.actual, &fixture.surface);
}

#[test]
fn protection_plan_calibration_coverage_and_ledger_terms() {
    let fixture = fixture();
    checks::assert_calibration(&fixture.actual, &fixture.surface, &fixture.d076);
}
