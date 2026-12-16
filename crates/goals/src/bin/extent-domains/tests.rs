use super::*;

fn fixture() -> Sample {
    Sample {
        lengths: vec![18, 31],
        masks: vec![0, 15],
        logical: 1536,
        history: 1536,
        repair: 1,
        audit: 2,
        shared: 20000,
        link: 20,
        foreground: 40,
        replay: 60,
        cold: 2 * 25 + 16 * 504 + 4 * 408,
        catalog: 2 * 408 + 57 + 2 * 504,
    }
}

fn report() -> Value {
    let s = fixture();
    let hash = "b".repeat(64);
    let (base, links) = s.project(2).unwrap();
    let arm = json!({
        "schedule":{"marker":172,"mode":"online","lengths":s.lengths,"plan":{"masks":s.masks},"loads":{"links":links}},
        "metadata":{"retained_bytes":236,"audit_replay_bytes":60},
        "inventory":{"manifest_sha256":hash,"ranges":2,"object_bytes":49},
        "assessment":{"movement_bps":10,"scan_bps":10,"point_bps":20},
        "row":{"coded_bytes":100,"peak_link_bytes":16}
    });
    let mut control = arm.clone();
    control["metadata"]["retained_bytes"] = json!(172);
    json!({
        "schema":"qoredb-goals/bench-extent/v1","status":"passed",
        "sizes":{"payload_bytes":[128,128]},"runs":[arm,control],
        "budget":{"values":{"schema":"qoredb-goals/pack-budget/v1","history_bytes":1536,"repair_seconds":1,"audit_seconds":2,"link_bps":20,"shared_bps":20000}},
        "comparison":{"manifest_sha256":hash,"logical_bytes":1536,"extents":{"policies":[
            {"label":"extent","grouped":true,"turns":1,"cost":{
                "catalog_bytes_per_sweep":s.catalog,"cold_open_bytes":s.cold,"logical_bytes":1536,
                "history_bytes":1536,"link_bps":16,"rescheduled_shared_bps":base["shared_bps"]
            }}
        ]}}
    })
}

#[test]
fn every_survivor_supplies_one_group_and_rounding_is_per_range() {
    let s = Sample::load(&report()).unwrap();
    for (k, h) in [(2, 25), (3, 17), (4, 13)] {
        let (bill, links) = s.project(k).unwrap();
        let n = k + 2;
        for i in 0..n {
            for j in 0..n {
                let charge = (2 * i..2 * i + 2)
                    .map(|a| links[a][2 * j] + links[a][2 * j + 1])
                    .sum::<u64>();
                assert_eq!(charge, if i == j { 0 } else { h });
            }
        }
        assert_eq!(bill["repair_phase_bps"], n as u64 * h + s.catalog + s.cold);
        assert_eq!(bill["return_phase_bps"], k as u64 * h + s.catalog);
        assert_eq!(bill["shared_bps"], n as u64 * h + s.catalog + s.cold + 70);
        assert_eq!(bill["decodable_if_folded"], k == 2);
        assert_eq!(bill["floor_exceeds_quarter_link"], true);
        assert_eq!(bill["within_byte_screens_at_quarter_link"], false);
    }
}

#[test]
fn keep_the_larger_phase_and_both_headroom_limits() {
    let mut s = fixture();
    s.audit = 11;
    s.repair = 10;
    s.link = 3;
    s.shared = 2502;
    let price = |s: &Sample| s.project(2).unwrap().0;
    assert_eq!(price(&s)["shared_bps"], 1881 + 50 + 40 + 6);
    assert_eq!(price(&s)["within_byte_screens"], true);
    s.link = 2;
    assert_eq!(price(&s)["within_byte_screens"], false);
    s.link = 3;
    s.shared = 2471;
    assert_eq!(price(&s)["shared_shortfall_bps"], 1);
    assert_eq!(price(&s)["within_byte_screens"], false);
}

#[test]
fn reject_incoherent_or_unbounded_controls() {
    for (path, bad) in [
        ("/status", json!("failed")),
        ("/comparison/logical_bytes", json!(1)),
        ("/sizes/payload_bytes/0", json!(u64::MAX)),
        ("/budget/values/audit_seconds", json!(1)),
        ("/runs/0/assessment/point_bps", json!(u64::MAX)),
        ("/runs/1/schedule/lengths/1", json!(32)),
        ("/runs/0/row/peak_link_bytes", json!(0)),
        ("/runs/0/inventory/manifest_sha256", json!("wrong")),
        (
            "/comparison/extents/policies/0/cost/rescheduled_shared_bps",
            json!(0),
        ),
    ] {
        let mut input = report();
        *input.pointer_mut(path).unwrap() = bad;
        assert!(Sample::load(&input).is_err(), "{path}");
    }
    for key in ["lengths", "plan", "loads"] {
        let mut input = report();
        for i in 0..2 {
            input["runs"][i]["schedule"][key] = Value::Null;
        }
        assert!(Sample::load(&input).is_err());
    }
}

#[test]
fn balanced_replay_assigns_the_even_parity_bit_and_uses_actual_lengths() {
    let masks = mask_stream(
        &json!({"mode":"balanced","plan":null}),
        &[100, 1, 2, 3, 4, 5, 6, 7, 8],
    )
    .unwrap();
    assert_eq!(masks, [0, 9, 10, 3, 12, 5, 6, 15, 9]);
    let mut s = fixture();
    s.history = u64::MAX;
    assert!(s.project(2).is_err());
}
