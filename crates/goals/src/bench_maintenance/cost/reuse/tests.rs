use super::*;

const ID: [u8; 16] = [10; 16];

fn due(slot: u64) -> u64 {
    slot * 1_000_000_000 / 600
}

fn turn(reuse: bool, delta: i64, locked_head: u64) -> Value {
    let overhead = framing(ID).unwrap();
    let decoded = [MIB4, (MIB4 as i64 + delta) as u64];
    let payload = decoded.map(|n| n - overhead);
    let rows = if reuse && delta == 0 { 2 } else { 1 };
    let bytes = decoded[..rows as usize].iter().sum::<u64>();
    let closed = locked_head == 1 + rows;
    let count = SLOTS as u64;
    let through = if closed { 3 + count } else { 1 + rows };
    let postings = 1 + 1024 * rows + if closed { count } else { 0 };
    let cut_limited = if rows == 2 { "index" } else { "limit" };
    let limited_head = if closed { "index" } else { "limit" };
    let pre = locked_head.saturating_sub(3);
    let lock = if pre == 0 {
        1_000
    } else {
        due(pre - 1) + 2_000
    };
    let acks: Vec<_> = (0..SLOTS as u64)
        .map(|slot| {
            let due = due(slot);
            let issue = if 4 + slot <= locked_head {
                due + 10
            } else {
                (due + 10).max(lock + 70)
            };
            json!({
                "slot": slot,
                "due_ns": due,
                "issue_ns": issue,
                "done_ns": issue + 1_000,
                "sequence": 4 + slot,
            })
        })
        .collect();
    json!({
        "reuse": reuse,
        "stage_start_ns": 10,
        "stage_ns": if reuse { 5 } else { 0 },
        "stage_head": if reuse { 3 } else { 2 },
        "lock_ns": lock,
        "rss_before": 1_000,
        "rss_staged": 2_000,
        "high_water": 4_096,
        "staged_events": 4 * rows,
        "staged_terms": 1024 * rows,
        "limited_head": limited_head,
        "arm": {
            "shape": "dense256",
            "delta": delta,
            "refresh": false,
            "payload_bytes": payload,
            "decoded": decoded,
            "event": {
                "previous": 1,
                "snapshot": 2,
                "locked_head": locked_head,
                "original_rows": 1,
                "original_bytes": MIB4,
                "refreshed": false,
                "installed_rows": rows,
                "installed_bytes": bytes,
                "prepare_ns": 10,
                "wait_ns": 20,
                "select_ns": 30,
                "install_ns": 40,
                "hold_ns": 70,
            },
            "writer_us": 0,
            "signal_ns": 5,
            "intervening_ns": 10,
            "acks": acks,
            "observed_through": through,
            "observed_postings": postings,
            "limited": cut_limited,
            "final_head": 3 + count,
            "final_events": 9 + count,
            "final_payload_bytes": 6 + payload[0] + payload[1] + count * 1024,
        },
    })
}

fn trace(cases: &[(i64, bool, u64)]) -> Value {
    let trials: Vec<_> = cases
        .iter()
        .map(|&(delta, reuse, locked)| turn(reuse, delta, locked))
        .collect();
    json!({
        "schema": REUSE_SCHEMA,
        "synthetic": true,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "store_id": ID,
        "protocol_sha256": sha256_hex(REUSE_PROTOCOL),
        "fixture_sha256": sha256_hex(b"reuse test fixture"),
        "trials": trials,
    })
}

fn closed_trace() -> Value {
    trace(&[(1, false, 3), (1, true, 3), (0, true, 3), (0, false, 3)])
}

fn prefix_trace() -> Value {
    trace(&[(1, false, 3), (1, true, 3), (0, true, 4), (0, false, 4)])
}

fn repin(value: &Value) -> Result<Value> {
    let raw = serde_json::to_vec(value).unwrap();
    review(&raw, &sha256_hex(&raw))
}

fn rejects(base: &Value, changes: &[(&str, Value)]) {
    for (path, replacement) in changes {
        let mut changed = base.clone();
        let target = changed.pointer_mut(path).unwrap();
        assert_ne!(*target, *replacement, "ineffective mutation at {path}");
        *target = replacement.clone();
        assert!(repin(&changed).is_err(), "{path}");
    }
}

#[test]
fn closed_once_positive_trace_checks_accounting_and_metrics() {
    let value = closed_trace();
    let raw = serde_json::to_vec(&value).unwrap();
    let report = review(&raw, &sha256_hex(&raw)).unwrap();
    assert_eq!(report["status"], "closed_once");
    assert_eq!(report["synthetic"], true);
    for key in [
        "qualification_evidence",
        "promotion",
        "deployment_authorized",
    ] {
        assert_eq!(report[key], false);
    }
    assert_eq!(report["raw_sha256"], sha256_hex(&raw));
    assert_eq!(report["fixture_sha256"], value["fixture_sha256"]);
    assert_eq!(report["protocol_sha256"], sha256_hex(REUSE_PROTOCOL));
    assert_eq!(report["cut_3_served"], true);
    assert_eq!(report["trials"].as_array().unwrap().len(), 4);
    assert_eq!(report["pairs"].as_array().unwrap().len(), 2);
    assert_eq!(report["reasons"], json!([]));
    let ordinary = &report["trials"][0];
    assert_eq!(ordinary["closed"], false);
    assert_eq!(ordinary["installed_rows"], 1);
    assert_eq!(ordinary["staged_terms"], 1024);
    assert_eq!(ordinary["observed_through"], 2);
    assert_eq!(ordinary["limited"], "limit");
    assert_eq!(ordinary["limited_head"], "limit");
    let reuse = &report["trials"][2];
    assert_eq!(reuse["reuse"], true);
    assert_eq!(reuse["delta"], 0);
    assert_eq!(reuse["closed"], true);
    assert_eq!(reuse["installed_rows"], 2);
    assert_eq!(reuse["installed_bytes"], 2 * MIB4);
    assert_eq!(reuse["staged_events"], 8);
    assert_eq!(reuse["staged_terms"], 2048);
    assert_eq!(reuse["observed_through"], 1203);
    assert_eq!(reuse["observed_postings"], 1 + 2048 + 1200);
    assert_eq!(reuse["limited"], "index");
    assert_eq!(reuse["limited_head"], "index");
    assert_eq!(reuse["acknowledged_by_horizon"], 1200);
    assert_eq!(reuse["unissued"], 0);
    assert_eq!(reuse["outstanding"], 0);
    assert_eq!(reuse["queue_p99_ns"], 10);
    assert_eq!(reuse["issue_p99_ns"], 1000);
    assert_eq!(reuse["scheduled_p99_ns"], 1010);
    assert_eq!(report["pairs"][0]["order"], "ordinary_first");
    assert_eq!(report["pairs"][0]["delta"], 1);
    assert_eq!(report["pairs"][1]["order"], "reuse_first");
    assert_eq!(report["pairs"][1]["delta"], 0);
    assert_eq!(report["pairs"][1]["ordinary_index"], 3);
    assert_eq!(report["pairs"][1]["reuse_index"], 2);
    assert_eq!(report["pairs"][1]["scheduled_p99_delta_ns"], 0);
}

#[test]
fn prefix_only_reports_served_cut_three_without_closure() {
    let report = repin(&prefix_trace()).unwrap();
    assert_eq!(report["status"], "prefix_only");
    assert_eq!(report["cut_3_served"], true);
    assert_eq!(report["reasons"], json!([]));
    let reuse = &report["trials"][2];
    assert_eq!(reuse["closed"], false);
    assert_eq!(reuse["observed_through"], 3);
    assert_eq!(reuse["observed_postings"], 1 + 2048);
    assert_eq!(reuse["limited"], "index");
    assert_eq!(reuse["limited_head"], "limit");
}

#[test]
fn closure_cannot_be_claimed_without_exact_locked_head() {
    rejects(
        &prefix_trace(),
        &[
            ("/trials/2/arm/observed_through", json!(1203)),
            ("/trials/2/limited_head", json!("index")),
            ("/trials/2/arm/observed_postings", json!(1 + 2048 + 1200)),
        ],
    );
    rejects(
        &closed_trace(),
        &[
            ("/trials/2/arm/event/locked_head", json!(4)),
            ("/trials/2/arm/observed_through", json!(3)),
            ("/trials/2/arm/observed_postings", json!(1 + 2048)),
            ("/trials/2/limited_head", json!("limit")),
            ("/trials/2/arm/limited", json!("limit")),
        ],
    );
}

#[test]
fn comparison_stops_at_first_failure_and_requires_exact_fit_only_then() {
    let two = trace(&[(1, false, 3), (1, true, 3)]);
    assert!(repin(&two).is_err());
    let mut failed = two;
    failed["trials"][1]["arm"]["event"]["hold_ns"] = json!(LIMIT_NS + 1);
    let report = repin(&failed).unwrap();
    assert_eq!(report["status"], "writer_refuted");
    assert_eq!(report["cut_3_served"], false);
    assert_eq!(report["trials"][1]["reasons"], json!(["writer_hold"]));
    assert_eq!(report["pairs"][0]["reasons"], json!(["reuse_invalid"]));
    assert_eq!(report["reasons"], json!(["reuse_invalid"]));

    let mut four = closed_trace();
    four["trials"][1]["arm"]["event"]["hold_ns"] = json!(LIMIT_NS + 1);
    assert!(repin(&four).is_err());

    let mut second_fail = closed_trace();
    second_fail["trials"][3]["arm"]["event"]["hold_ns"] = json!(LIMIT_NS + 1);
    let report = repin(&second_fail).unwrap();
    assert_eq!(report["status"], "writer_refuted");
    assert_eq!(report["pairs"][0]["passed"], true);
    assert_eq!(report["pairs"][1]["passed"], false);
    assert_eq!(report["pairs"][1]["reasons"], json!(["ordinary_invalid"]));
    assert_eq!(report["reasons"], json!(["ordinary_invalid"]));

    let mut swapped = closed_trace();
    swapped["trials"].as_array_mut().unwrap().swap(2, 3);
    assert!(repin(&swapped).is_err());
    let mut swapped = closed_trace();
    swapped["trials"].as_array_mut().unwrap().swap(0, 1);
    assert!(repin(&swapped).is_err());
    let mut three = closed_trace();
    three["trials"].as_array_mut().unwrap().pop();
    assert!(repin(&three).is_err());
}

#[test]
fn corrupted_clocks_and_stage_relations_are_rejected() {
    rejects(
        &closed_trace(),
        &[
            ("/trials/0/stage_start_ns", json!(0)),
            ("/trials/0/stage_start_ns", json!(MAX_NS + 1)),
            ("/trials/0/stage_ns", json!(1)),
            ("/trials/1/stage_ns", json!(0)),
            ("/trials/1/stage_ns", json!(MAX_NS + 1)),
            ("/trials/1/stage_head", json!(2)),
            ("/trials/1/stage_head", json!(4)),
            ("/trials/0/stage_head", json!(3)),
            ("/trials/0/arm/signal_ns", json!(0)),
            ("/trials/1/arm/signal_ns", json!(11)),
            ("/trials/0/lock_ns", json!(0)),
            ("/trials/0/lock_ns", json!(29)),
            ("/trials/1/lock_ns", json!(34)),
            ("/trials/0/arm/event/wait_ns", json!(0)),
            ("/trials/0/arm/event/prepare_ns", json!(MAX_NS + 1)),
            ("/trials/0/arm/event/select_ns", json!(0)),
            ("/trials/0/arm/event/install_ns", json!(0)),
            ("/trials/0/arm/event/hold_ns", json!(0)),
            ("/trials/0/arm/event/hold_ns", json!(69)),
            ("/trials/0/arm/event/hold_ns", json!(MAX_NS)),
            ("/trials/0/arm/writer_us", json!(1)),
            ("/trials/0/arm/intervening_ns", json!(0)),
            ("/trials/0/arm/intervening_ns", json!(MAX_NS + 1)),
            ("/trials/0/arm/refresh", json!(true)),
            ("/trials/0/arm/event/refreshed", json!(true)),
        ],
    );
}

#[test]
fn peak_and_other_protocol_bounds_refute_without_rejecting_input() {
    let mut at_limit = closed_trace();
    for index in 0..4 {
        at_limit["trials"][index]["high_water"] = json!(PEAK_LIMIT);
    }
    assert_eq!(repin(&at_limit).unwrap()["status"], "closed_once");

    let mut over = trace(&[(1, false, 3), (1, true, 3)]);
    over["trials"][1]["high_water"] = json!(PEAK_LIMIT + 1);
    let report = repin(&over).unwrap();
    assert_eq!(report["status"], "writer_refuted");
    assert_eq!(report["trials"][1]["reasons"], json!(["observed_peak"]));
    assert_eq!(report["pairs"][0]["reasons"], json!(["reuse_invalid"]));
    assert_eq!(report["reasons"], json!(["reuse_invalid"]));

    let mut slow = trace(&[(1, false, 3), (1, true, 3)]);
    slow["trials"][1]["arm"]["intervening_ns"] = json!(LIMIT_NS + 1);
    let report = repin(&slow).unwrap();
    assert_eq!(report["status"], "writer_refuted");
    assert_eq!(
        report["trials"][1]["reasons"],
        json!(["intervening_commit"])
    );
    assert_eq!(
        report["pairs"][0]["reasons"],
        json!(["reuse_invalid", "added_intervening"])
    );

    let mut added = closed_trace();
    added["trials"][2]["arm"]["intervening_ns"] = json!(10_000_011);
    let report = repin(&added).unwrap();
    assert_eq!(report["status"], "writer_refuted");
    assert_eq!(report["pairs"][0]["passed"], true);
    assert_eq!(report["pairs"][1]["reasons"], json!(["added_intervening"]));
    assert_eq!(report["pairs"][1]["intervening_delta_ns"], 10_000_001);
    assert_eq!(report["reasons"], json!(["added_intervening"]));

    let mut late = closed_trace();
    for ack in &mut late["trials"][2]["arm"]["acks"].as_array_mut().unwrap()[1..14] {
        ack["done_ns"] = json!(ack["due_ns"].as_u64().unwrap() + 12_000_000);
    }
    let report = repin(&late).unwrap();
    assert_eq!(report["status"], "writer_refuted");
    assert_eq!(report["pairs"][1]["reasons"], json!(["added_p99"]));
}

#[test]
fn receipt_stage_order_is_enforced() {
    let mut late = prefix_trace();
    late["trials"][2]["stage_start_ns"] = json!(1_500);
    assert!(repin(&late).is_err());
    let mut issued = prefix_trace();
    issued["trials"][2]["stage_head"] = json!(4);
    issued["trials"][2]["stage_start_ns"] = json!(1);
    issued["trials"][2]["stage_ns"] = json!(1);
    issued["trials"][2]["arm"]["signal_ns"] = json!(1);
    assert!(repin(&issued).is_err());
}

#[test]
fn receipts_must_allow_the_recorded_writer_boundary() {
    let mut impossible = prefix_trace();
    impossible["trials"][2]["arm"]["acks"][0]["issue_ns"] = json!(2_001);
    impossible["trials"][2]["arm"]["acks"][0]["done_ns"] = json!(3_001);
    assert!(repin(&impossible).is_err());
    let mut early = closed_trace();
    early["trials"][2]["arm"]["acks"][0]["issue_ns"] = json!(500);
    early["trials"][2]["arm"]["acks"][0]["done_ns"] = json!(1_069);
    assert!(repin(&early).is_err());
    early["trials"][2]["arm"]["acks"][0]["done_ns"] = json!(1_070);
    assert_eq!(repin(&early).unwrap()["status"], "closed_once");
}

#[test]
fn strict_pins_protocol_and_nested_objects() {
    let value = closed_trace();
    let raw = serde_json::to_vec(&value).unwrap();
    let pin = sha256_hex(&raw);
    assert!(review(&raw, &"0".repeat(64)).is_err());
    assert!(review(&raw[..raw.len() - 1], &pin).is_err());
    let mut newline = raw.clone();
    newline.push(b'\n');
    for bytes in [
        newline,
        serde_json::to_vec_pretty(&value).unwrap(),
        vec![b'0'; MAX_INPUT + 1],
    ] {
        assert!(review(&bytes, &sha256_hex(&bytes)).is_err());
    }
    for object in [
        "",
        "/trials/0",
        "/trials/0/arm",
        "/trials/0/arm/event",
        "/trials/0/arm/acks/0",
    ] {
        let mut bad = value.clone();
        bad.pointer_mut(object).unwrap()["extra"] = json!(1);
        assert!(repin(&bad).is_err(), "{object}");
    }
    rejects(
        &value,
        &[
            ("/synthetic", json!(false)),
            ("/qualification_evidence", json!(true)),
            ("/promotion", json!(true)),
            ("/deployment_authorized", json!(true)),
            ("/schema", json!("qoredb-goals/handoff-reuse/v2")),
            ("/protocol_sha256", json!(sha256_hex(b"modified"))),
            ("/fixture_sha256", json!("0".repeat(64))),
            ("/store_id/0", json!(123)),
            ("/trials/0/arm/shape", json!("sparse")),
            ("/trials/0/arm/delta", json!(-2)),
        ],
    );
}

#[test]
fn accounting_and_calibration_cannot_be_relabelled() {
    rejects(
        &closed_trace(),
        &[
            ("/trials/2/arm/event/installed_rows", json!(1)),
            ("/trials/2/arm/event/installed_bytes", json!(MIB4)),
            ("/trials/2/staged_events", json!(4)),
            ("/trials/2/staged_terms", json!(1024)),
            ("/trials/2/arm/observed_postings", json!(1 + 2048)),
            ("/trials/2/arm/final_head", json!(1204)),
            ("/trials/2/arm/final_events", json!(1210)),
            ("/trials/2/arm/final_payload_bytes", json!(1)),
            ("/trials/2/arm/event/original_rows", json!(2)),
            ("/trials/2/arm/event/original_bytes", json!(1)),
            ("/trials/2/arm/event/locked_head", json!(2)),
            ("/trials/2/arm/payload_bytes/0", json!(MIB4)),
            ("/trials/2/arm/decoded/1", json!(MIB4 + 2)),
            ("/trials/2/rss_before", json!(0)),
            ("/trials/2/rss_staged", json!(0)),
            ("/trials/2/high_water", json!(0)),
            ("/trials/2/high_water", json!(3_000)),
            ("/trials/2/rss_before", json!(4097)),
            ("/trials/2/rss_staged", json!(4097)),
        ],
    );
}
