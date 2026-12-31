//! Shared diversion packets: what does retiring bounded routing state cost?
#[path = "selvedge/bill.rs"]
mod bill;
#[path = "selvedge/calendar.rs"]
mod calendar;
#[path = "thimble/cost.rs"]
mod cost;
#[path = "selvedge/finite.rs"]
mod finite;
#[path = "folio_price/ledger.rs"]
mod ledger;
#[path = "selvedge/loom.rs"]
mod loom;
#[path = "selvedge/online.rs"]
mod online;
#[path = "slot_price/planes.rs"]
mod planes;
#[path = "selvedge/renew.rs"]
mod renew;
#[path = "apron/traffic.rs"]
mod traffic;

use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};

const DAY: u128 = 86_400 * ledger::RECEIPT_CHECKS;
const WEEK: u128 = 7 * DAY;
const REPAIR: &[u8] = include_bytes!("../../../docs/research/repair-plan.json");
const FRONTIER: &[u8] = include_bytes!("../../../docs/research/frontier-plan.json");
const NEEDLE: &[u8] = include_bytes!("../../../docs/research/needle-protocol.md");
const TWINE: &[u8] = include_bytes!("../../../docs/research/twine-protocol.md");
const LOOM: &[u8] = include_bytes!("../../../docs/research/loom-protocol.md");
const SELVEDGE: &[u8] = include_bytes!("../../../docs/research/selvedge-protocol.md");
const APRON: &[u8] = include_bytes!("../../../docs/research/apron-protocol.md");

fn digest(v: &Value) -> String {
    sha256_hex(&serde_json::to_vec(v).unwrap())
}

fn emit(name: &str, plan: &[u8], mut v: Value) {
    v["schema"] = json!(format!("qoredb-goals/{}/v1", name.to_lowercase()));
    v["protocol_sha256"] = json!(sha256_hex(plan));
    v["needle_protocol_sha256"] = json!(sha256_hex(NEEDLE));
    v["twine_protocol_sha256"] = json!(sha256_hex(TWINE));
    v["day"] = json!(DAY);
    v["week"] = json!(WEEK);
    v["synthetic"] = json!(true);
    for key in [
        "hardware_timing",
        "promotion",
        "qualification_evidence",
        "deployment_authorized",
    ] {
        v[key] = json!(false);
    }
    println!("\nQOREDB_{name} {v}");
}

// The verdict is for the frozen experiment, not a universal no-fit.
// Keep a passing relaxation alongside the failing charged case.
fn check_limits(pb: u128, rows: &[Value], online: &Value) {
    assert_eq!(rows.len(), 8);
    for g in rows {
        let variant = |name: &str| {
            g["rows"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["tariff"] == name)
                .unwrap()
        };
        let stream = &variant("stream")["week_1"];
        assert!(stream.is_null() || stream["not_excluded"] == false);
        if pb == 10 {
            assert!(stream.is_null());
            continue;
        }
        if g["h"] == 40 && g["ordinal"] == 6 {
            assert!(stream["untimed_bps"].as_u64().unwrap() < 8_000_000_000);
            assert!(g["direct_bps"].as_u64().unwrap() > 8_000_000_000);
        }
        if g["h"] == 32 && g["ordinal"] == 6 {
            assert_eq!(variant("test_only")["week_1"]["not_excluded"], true);
            assert_eq!(variant("test_only")["week_4"]["not_excluded"], false);
        }
    }
    assert_eq!(online["geometry"]["resident_fit"], pb == 2);
    if pb == 2 {
        let fits = |name: &str, block: u64| {
            online["rates"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["mode"] == name && v["block_size"] == block)
                .unwrap()["fits_transfer"]
                .as_bool()
                .unwrap()
        };
        assert!(fits("held_sources", 512));
        assert!(!fits("held_sources", 4096) && !fits("external_proof", 512));
        assert!(!fits("end_fold", 512));
    }
}

#[test]
fn bounded_diversions() {
    let params = ledger::Params::from_plans(REPAIR, FRONTIER);
    let mut histories = vec![];
    let mut panels = vec![];
    for &pb in &params.sizes_pb {
        let frames = params.old_frames(pb);
        let cases = loom::grid(frames);
        let rows: Vec<_> = cases.iter().map(|g| g.report()).collect();
        let fingerprint = digest(&json!(rows));
        histories.push(json!({"pb":pb,"frames":frames,"rows":rows,"rows_sha256":fingerprint}));
        let f = planes::fixed(&params, pb);
        let prices = cost::Prices::new(&params, &f);
        let charges = cases
            .iter()
            .map(|&g| bill::price(&params, &f, &prices, g))
            .collect::<Vec<_>>();
        let band = cases.iter().find(|g| g.h == 24 && g.ordinal == 8).unwrap();
        let tiers = online::panel(&params, &f, *band);
        check_limits(pb, &charges, &tiers);
        panels.push(json!({"control":f.report,"rows_sha256":fingerprint,"grid":charges,
            "control_prices":prices.controls(&params,&f),"clock_bps":cost::rate(prices.nav),"online":tiers}));
    }
    emit(
        "LOOM",
        LOOM,
        json!({"ram":loom::RAM,"panels":histories,"finite":finite::verify()}),
    );
    emit(
        "SELVEDGE",
        SELVEDGE,
        json!({"loom_protocol_sha256":sha256_hex(LOOM),
        "apron_protocol_sha256":sha256_hex(APRON),"repair_sha256":sha256_hex(REPAIR),
        "frontier_sha256":sha256_hex(FRONTIER),"star_inputs":planes::star_inputs(),
        "panels":panels}),
    );
}
