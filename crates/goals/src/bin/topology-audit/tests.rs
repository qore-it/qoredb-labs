//! Unit fixtures and negative controls for the independent topology audit.
//!
//! The pinned bills below are the production producer's values on the frozen
//! Mix calendar and the pilot page transcript. They anchor the independent
//! arithmetic, not a new measurement.

use super::model::{self, Calendar, LAYOUTS, LOADS, MAX_BODY, Service, ceiling};
use super::verify::*;
use super::{FROZEN_PLAN, PROTOCOL, SPEC};
use serde_json::{Value, json};

fn pb2() -> Calendar {
    Calendar {
        id: 0,
        pb: 2,
        history_bytes: 2_060_480_000_000_000,
        growth: 103_024_000,
        reads_bps: 7_639_961_143,
        writes_bps: 3_852_822_456,
        audit_bps: 3_179_753_087,
        repair_bps: 3_406_878_307,
        probe: true,
    }
}

fn pb10() -> Calendar {
    Calendar {
        id: 0,
        pb: 10,
        history_bytes: 10_302_400_000_000_000,
        growth: 103_024_000,
        reads_bps: 34_081_879_309,
        writes_bps: 17_575_728_276,
        audit_bps: 15_898_765_433,
        repair_bps: 17_034_391_535,
        probe: true,
    }
}

fn number(value: u128) -> Value {
    Value::from(u64::try_from(value).expect("fixture quantity fits u64"))
}

fn pages_value(counts: [u64; 4]) -> Value {
    let mut rows = vec![];
    for (index, &packets) in counts.iter().enumerate() {
        let shape = ["Opaque", "Logs", "Blend", "Shift"][index];
        for mode in ["Raw", "Single", "Packed", "Group4"] {
            let packed = mode == "Packed";
            let count = if packed { packets } else { 1_024 };
            let used = if packed { count * 4_000 } else { 4_194_304 };
            let waste = if packed { count * 96 } else { 0 };
            let mut row = json!({
                "shape": shape,
                "mode": mode,
                "pages": 1_024,
                "units": 1_024,
                "packets": count,
                "reads": 1_024,
                "max_packets_per_lookup": 1,
                "stored_bytes": count * 4_160 + 16 * 1_024,
                "used_bytes": used,
                "tail_waste_bytes": waste,
                "guard_bytes": count * 64,
                "locator_bytes": 16 * 1_024,
                "payload_capacity_bytes": count * 4_096,
                "cohort_packets": [count / 4, count / 4, count / 4, count / 4],
                "lz4_blocks": 1_024,
                "raw_fallback_blocks": 0,
            });
            if packed {
                row["lengths"] = json!(vec![used / 1_024; 1_024]);
            }
            rows.push(row);
        }
    }
    json!({
        "schema": "qoredb-topology/pages/v1",
        "plan_sha256": sha(SPEC),
        "plan_frozen_sha256": FROZEN_PLAN,
        "plan_frozen": true,
        "protocol_sha256": sha(PROTOCOL),
        "qualification_evidence": false,
        "constants": {
            "page_bytes": 4_096,
            "pages_per_shape": 1_024,
            "cohorts": 4,
            "packet_bytes": 4_096,
            "guard_bytes": 64,
            "locator_bytes": 16,
            "group_pages": 4,
            "group_plain_bytes": 16_384,
            "min_compression_bytes": 1_024,
        },
        "rows": rows,
    })
}

fn full_ledger(calendars: &[Calendar], bodies: &[u64; 5]) -> (Vec<u8>, Value) {
    let mut text = String::new();
    for calendar in calendars {
        for &layout in &LAYOUTS {
            for &demand in &LOADS {
                for &slow in &[100u128, 25] {
                    let service = Service {
                        p: calendar,
                        layout,
                        slow,
                        demand,
                    };
                    let limit = ceiling(|body| service.bill(body).blockers == 0);
                    let at = limit.map(|body| service.bill(body).value());
                    let next_body = match limit {
                        None => Some(0),
                        Some(body) if body == MAX_BODY => None,
                        Some(body) => Some(body + 1),
                    };
                    let next = next_body.map(|body| service.bill(body).value());
                    let samples: Vec<Value> = bodies
                        .iter()
                        .map(|&body| service.bill(body).value())
                        .collect();
                    let row = json!({
                        "id": calendar.id,
                        "pb": number(calendar.pb),
                        "layout": layout.name(),
                        "demand": demand.name(),
                        "slow": slow,
                        "timing": calendar.probe,
                        "limit": limit,
                        "at": at,
                        "next": next,
                        "samples": samples,
                    });
                    text.push_str(&serde_json::to_string(&row).expect("row serializes"));
                    text.push('\n');
                }
            }
        }
    }
    let oracle: Vec<Value> = calendars
        .iter()
        .map(|calendar| {
            let limit = ceiling(|body| calendar.lower(body) <= calendar.cap());
            let next_body = limit.map_or(Some(0), |body| (body < MAX_BODY).then_some(body + 1));
            json!({
                "pb": number(calendar.pb),
                "id": calendar.id,
                "limit": limit,
                "raw": number(calendar.lower(MAX_BODY)),
                "at": limit.map(|body| number(calendar.lower(body))),
                "next": next_body.map(|body| number(calendar.lower(body))),
            })
        })
        .collect();
    let rows = calendars.len() as u64 * 48;
    let plan = parse_object(SPEC, "plan").expect("plan parses");
    let cost = json!({
        "schema": "qoredb-topology/cost/v1",
        "plan_sha256": sha(SPEC),
        "mix_sha256": plan["mix_sha256"],
        "repair_sha256": plan["repair_sha256"],
        "qualification_evidence": false,
        "pages_sha256": sha(b"pages"),
        "ledger_sha256": "placeholder",
        "rows": rows,
        "bodies": bodies,
        "oracle": oracle,
    });
    (text.into_bytes(), cost)
}

#[test]
fn pages_recover_measured_bodies_and_reject_tampering() {
    let plan = parse_object(SPEC, "plan").expect("plan parses");
    verify_plan(&plan).expect("frozen plan anchors");
    let pages = pages_value([1_024, 256, 640, 832]);
    let bodies = verify_pages(&pages, &plan).expect("packed rows");
    assert_eq!(bodies, [1_000_000, 1_000_000, 250_000, 625_000, 812_500]);

    let mut bad = pages.clone();
    bad["rows"][6]["packets"] = json!(257);
    assert!(verify_pages(&bad, &plan).is_err());

    let mut bad = pages.clone();
    bad["rows"][6]["lengths"][0] = json!(5_000);
    assert!(verify_pages(&bad, &plan).is_err());

    let mut bad = pages.clone();
    bad["rows"][14]["cohort_packets"][0] = json!(209);
    assert!(verify_pages(&bad, &plan).is_err());

    let mut bad = pages.clone();
    bad["rows"][10]["reads"] = json!(1_023);
    assert!(verify_pages(&bad, &plan).is_err());

    let mut bad = pages.clone();
    bad["protocol_sha256"] = json!("0");
    assert!(verify_pages(&bad, &plan).is_err());
}

#[test]
fn production_anchor_bills_match_independent_model() {
    let p = pb2();
    let scan_service = Service {
        p: &p,
        layout: model::Layout::Triple4,
        slow: 100,
        demand: model::Load::Scan,
    };
    let scan = scan_service.bill(1_000_000);
    assert_eq!(
        scan.value(),
        json!({
            "all_local": false,
            "blockers": 64u64,
            "body": 1_000_000u64,
            "credit": [302_594_973u64, 302_594_973u64],
            "directional": true,
            "ingress": 2_608_388_921u64,
            "link": [1_304_194_460u64, 1_304_194_460u64],
            "overlap": false,
            "query": 203_906_250u64,
            "read": 6_203_145_246u64,
            "restore": 2_608_388_920u64,
            "source": [2_492_948_542u64, 2_492_948_542u64],
            "stored": 6_310_214_474_544_000u64,
            "target": 2_790_185_837u64,
            "uncached": false,
            "worst": false,
            "write": 3_369_424_737u64,
        })
    );
    let at = Service { ..scan_service }.bill(794_745);
    assert_eq!(at.blockers, 0);
    assert_eq!(at.stored, 5_064_845_152_435_200);
    assert_eq!(at.read, 5_207_893_086);
    assert_eq!(at.link, [1_046_801_661, 1_046_801_661]);
    let next = Service { ..scan_service }.bill(794_746);
    assert_eq!(next.blockers, 64);

    let p = pb10();
    let uniform = Service {
        p: &p,
        layout: model::Layout::Array8,
        slow: 25,
        demand: model::Load::Uniform,
    }
    .bill(1_000_000);
    assert!(uniform.link[0] > uniform.link[1]);
    assert_eq!(uniform.link, [1_742_474_741, 1_735_115_883]);
    assert_eq!(uniform.source, [3_157_804_876, 2_621_138_713]);
    assert_eq!(uniform.credit, [404_860_372, 404_860_372]);
    assert_eq!(uniform.ingress, 10_425_413_013);
    assert_eq!(uniform.read, 18_426_474_351);
    assert_eq!(uniform.write, 4_194_335_110);
    assert_eq!(uniform.stored, 16_825_974_470_476_800);
}

#[test]
fn ledger_round_trip_recomputes_every_field() {
    let calendars = [pb2(), pb10()];
    let bodies = [1_000_000, 1_000_000, 250_000, 625_000, 812_500];
    let (ledger, _) = full_ledger(&calendars, &bodies);
    let (rows, bills) = verify_ledger(&calendars, &bodies, &ledger).expect("consistent ledger");
    assert_eq!(rows, 96);
    let mut expected = 96 * 5;
    for calendar in &calendars {
        for &layout in &LAYOUTS {
            for &demand in &LOADS {
                for &slow in &[100u128, 25] {
                    let service = Service {
                        p: calendar,
                        layout,
                        slow,
                        demand,
                    };
                    let limit = ceiling(|body| service.bill(body).blockers == 0);
                    expected += usize::from(limit.is_some());
                    expected += usize::from(limit != Some(MAX_BODY));
                }
            }
        }
    }
    assert_eq!(bills, expected as u64);
}

#[test]
fn negative_controls_detect_altered_ledger() {
    let calendars = [pb2()];
    let bodies = [1_000_000, 1_000_000, 250_000, 625_000, 812_500];
    let (ledger, cost) = full_ledger(&calendars, &bodies);
    verify_ledger(&calendars, &bodies, &ledger).expect("baseline");

    let text = String::from_utf8(ledger.clone()).expect("utf8");
    let mut lines: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).expect("row"))
        .collect();

    let mut swapped = lines.clone();
    swapped.swap(0, 1);
    let bytes = swapped
        .iter()
        .map(|row| serde_json::to_string(row).expect("row"))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    assert!(verify_ledger(&calendars, &bodies, bytes.as_bytes()).is_err());

    for key in [
        "body",
        "stored",
        "read",
        "write",
        "query",
        "link",
        "source",
        "credit",
        "ingress",
        "target",
        "restore",
        "blockers",
        "directional",
        "overlap",
        "uncached",
        "worst",
        "all_local",
    ] {
        let mut altered = lines.clone();
        let sample = &mut altered[0]["samples"][0];
        let replacement = match &sample[key] {
            Value::Bool(flag) => json!(!flag),
            Value::Array(_) => json!([1, 2]),
            _ => json!(7),
        };
        sample[key] = replacement;
        let bytes = altered
            .iter()
            .map(|row| serde_json::to_string(row).expect("row"))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        assert!(
            verify_ledger(&calendars, &bodies, bytes.as_bytes()).is_err(),
            "altering sample {key} must be rejected"
        );
    }

    lines[0]["limit"] = json!(lines[0]["limit"].as_u64().unwrap() + 1);
    let bytes = lines
        .iter()
        .map(|row| serde_json::to_string(row).expect("row"))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    assert!(verify_ledger(&calendars, &bodies, bytes.as_bytes()).is_err());

    let mut truncated = text.lines().take(47).collect::<Vec<_>>().join("\n") + "\n";
    assert!(verify_ledger(&calendars, &bodies, truncated.as_bytes()).is_err());
    truncated.push_str("{}\n");
    assert!(verify_ledger(&calendars, &bodies, truncated.as_bytes()).is_err());

    let oracle = verify_oracle(&calendars, &cost).expect("oracle");
    assert_eq!(oracle, 1);
    let mut bad_oracle = cost.clone();
    bad_oracle["oracle"][0]["limit"] = json!(1);
    assert!(verify_oracle(&calendars, &bad_oracle).is_err());
}

#[test]
fn cost_anchors_reject_wrong_digests_and_totals() {
    let calendars = [pb2()];
    let bodies = [1_000_000, 1_000_000, 250_000, 625_000, 812_500];
    let (ledger, mut cost) = full_ledger(&calendars, &bodies);
    let ledger_sha = sha(&ledger);
    cost["ledger_sha256"] = json!(ledger_sha);
    let plan = parse_object(SPEC, "plan").expect("plan parses");
    verify_cost(&cost, &plan, &sha(b"pages"), &ledger_sha, &bodies, 48).expect("anchored cost");

    let mut bad = cost.clone();
    bad["rows"] = json!(47);
    assert!(verify_cost(&bad, &plan, &sha(b"pages"), &ledger_sha, &bodies, 48).is_err());

    let mut bad = cost.clone();
    bad["ledger_sha256"] = json!("0");
    assert!(verify_cost(&bad, &plan, &sha(b"pages"), &ledger_sha, &bodies, 48).is_err());

    let mut bad = cost.clone();
    bad["bodies"] = json!([1, 1, 1, 1, 1]);
    assert!(verify_cost(&bad, &plan, &sha(b"pages"), &ledger_sha, &bodies, 48).is_err());

    assert!(verify_cost(&cost, &plan, &sha(b"pages"), &ledger_sha, &bodies, 49).is_err());
}

#[test]
fn input_anchors_reject_a_short_mix() {
    let mix = json!({
        "schema": "qoredb-mix/evidence/v1",
        "qualification_evidence": false,
        "costs": [],
    });
    assert!(verify_mix(&mix).is_err());
    let plan = parse_object(SPEC, "plan").expect("plan parses");
    assert!(verify_repair(b"{}", &plan).is_err());
}
