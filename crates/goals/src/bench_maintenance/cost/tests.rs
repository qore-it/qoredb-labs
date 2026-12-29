use super::*;

const ID: [u8; 16] = [10; 16];

fn arm(shape: &str, delta: i64, refresh: bool, timed: bool) -> Value {
    let decoded = [MIB4, (MIB4 as i64 + delta) as u64];
    let payload = decoded.map(|n| n - framing(ID).unwrap());
    let closed = refresh && delta <= 0;
    let rows = 1 + u64::from(closed);
    let bytes = decoded[..rows as usize].iter().sum::<u64>();
    let count = if timed { SLOTS as u64 } else { 0 };
    let postings = match shape {
        "sparse" => 5,
        "dense256" => 1024,
        _ => 4,
    };
    let acks:Vec<_> = (0..count).map(|slot|{
        let due = slot*1_000_000_000/600;
        json!({"slot":slot, "due_ns":due,"issue_ns":due+10,"done_ns":due+1_000,"sequence":4+slot})
    }).collect();
    json!({
        "shape":shape,"delta":delta,"refresh":refresh,"payload_bytes":payload,"decoded":decoded,
        "event":{
            "previous":1,"snapshot":2,"locked_head":3,
            "original_rows":1,"original_bytes":MIB4,"refreshed":refresh,
            "installed_rows":rows,"installed_bytes":bytes,
            "prepare_ns":10,"wait_ns":20,"select_ns":30,"install_ns":40,"hold_ns":70
        },
        "signal_ns": if timed { 5 } else { 0 }, "intervening_ns":10, "writer_us":0,
        "acks":acks, "observed_through":if closed { 3 + count } else { 2 },
        "observed_postings":1+rows*postings+if closed{count}else{0},
        "limited": if closed { "index" } else { "limit" },
        "final_head":3+count,"final_events":9+count,
        "final_payload_bytes":6+payload[0]+payload[1]+count*1024,
    })
}

fn trace(pairs: usize) -> Value {
    let mut matrix = Vec::new();
    for shape in ["sparse", "dense256", "overflow257"] {
        for delta in -1..=1 {
            for refresh in [false, true] {
                matrix.push(arm(shape, delta, refresh, false));
            }
        }
    }
    let timed: Vec<_> = [(1, false), (1, true), (0, true), (0, false)]
        .into_iter()
        .take(2 * pairs)
        .map(|(delta, refresh)| arm("dense256", delta, refresh, true))
        .collect();
    json!({
        "schema":SCHEMA,"synthetic":true,"qualification_evidence":false,
        "promotion":false,"deployment_authorized":false,"store_id":ID,
        "protocol_sha256":sha256_hex(PROTOCOL),"fixture_sha256":sha256_hex(b"test fixture"),
        "matrix":matrix,"timed":timed,
    })
}

fn repin(value: &Value) -> Result<Value> {
    let raw = serde_json::to_vec(value).unwrap();
    review(&raw, &sha256_hex(&raw))
}

#[test]
fn matched_trace_checks_both_clocks_and_charges_discarded_work() {
    let mut value = trace(2);
    value["timed"][0]["acks"].as_array_mut().unwrap().reverse();
    let report = repin(&value).unwrap();
    assert_eq!(report["status"], "within_bounds");
    assert_eq!(report["synthetic"], true);
    for key in [
        "qualification_evidence",
        "promotion",
        "deployment_authorized",
    ] {
        assert_eq!(report[key], false);
    }
    assert_eq!(report["fixture_sha256"], value["fixture_sha256"]);
    assert_eq!(report["matrix"].as_array().unwrap().len(), 18);
    assert_eq!(report["timed"].as_array().unwrap().len(), 4);
    let split = &report["timed"][1];
    assert_eq!(split["closed"], false);
    assert_eq!(split["analyzed_bytes"], 2 * MIB4);
    assert_eq!(split["discarded_bytes"], MIB4);
    assert_eq!(split["installed_rows"], 1);
    assert_eq!(split["queue_p99_ns"], 10);
    assert_eq!(split["issue_p99_ns"], 990);
    assert_eq!(split["scheduled_p99_ns"], 1000);
    assert_eq!(report["timed"][2]["analyzed_bytes"], 3 * MIB4);
    assert_eq!(report["timed"][2]["observed_through"], 1203);
    assert_eq!(report["reasons"], json!([]));
}

#[test]
fn strict_pin_protocol_and_nested_objects() {
    let value = trace(2);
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
    for object in ["", "/matrix/0", "/matrix/0/event", "/timed/0/acks/0"] {
        let mut bad = value.clone();
        bad.pointer_mut(object).unwrap()["extra"] = json!(1);
        assert!(repin(&bad).is_err(), "{object}");
    }
}

fn rejects(changes: &[(&str, Value)]) {
    let base = trace(2);
    for (path, replacement) in changes {
        let mut changed = base.clone();
        let target = changed.pointer_mut(path).unwrap();
        assert_ne!(*target, *replacement, "ineffective mutation at {path}");
        *target = replacement.clone();
        assert!(repin(&changed).is_err(), "{path}");
    }
}

#[test]
fn boundary_counters_and_history_cannot_be_relabelled() {
    rejects(&[
        ("/promotion", json!(true)),
        ("/qualification_evidence", json!(true)),
        ("/protocol_sha256", json!(sha256_hex(b"modified"))),
        ("/fixture_sha256", json!("0".repeat(64))),
        ("/store_id/0", json!(123)),
        ("/matrix/0/signal_ns", json!(5)),
        ("/matrix/0/event/previous", json!(2)),
        ("/matrix/0/event/snapshot", json!(1)),
        ("/matrix/0/event/locked_head", json!(2)),
        ("/matrix/0/event/original_rows", json!(2)),
        ("/matrix/0/event/original_bytes", json!(1)),
        ("/matrix/0/event/refreshed", json!(true)),
        ("/matrix/0/event/installed_rows", json!(2)),
        ("/matrix/0/event/installed_bytes", json!(1)),
        ("/matrix/0/event/wait_ns", json!(0)),
        ("/matrix/0/event/prepare_ns", json!(MAX_NS + 1)),
        ("/matrix/0/event/select_ns", json!(60)),
        ("/matrix/0/intervening_ns", json!(0)),
        ("/matrix/0/decoded/1", json!(MIB4 + 2)),
        ("/matrix/0/payload_bytes/0", json!(MIB4 + 1)),
        ("/matrix/0/payload_bytes/1", json!(1)),
        ("/matrix/0/observed_through", json!(3)),
        ("/matrix/0/observed_postings", json!(7)),
        ("/matrix/0/limited", json!("index")),
        ("/matrix/0/final_head", json!(4)),
        ("/matrix/0/final_events", json!(10)),
        ("/matrix/0/final_payload_bytes", json!(7)),
        ("/timed/0/writer_us", json!(1)),
        ("/timed/0/signal_ns", json!(0)),
        ("/timed/0/signal_ns", json!(31)),
        ("/timed/1/observed_through", json!(1203)),
        ("/timed/2/observed_through", json!(3)),
    ]);
}

#[test]
fn complete_matched_matrix_and_calibration_are_required() {
    let base = trace(2);
    let mut missing = base.clone();
    missing["matrix"].as_array_mut().unwrap().pop();
    assert!(repin(&missing).is_err());
    let mut duplicate = base.clone();
    duplicate["matrix"][1] = duplicate["matrix"][0].clone();
    assert!(repin(&duplicate).is_err());
    let mut extra = base.clone();
    extra["matrix"][0]["acks"] = json!([base["timed"][0]["acks"][0]]);
    assert!(repin(&extra).is_err());
    let mut shifted = base;
    for index in [0, 1] {
        let item = &mut shifted["timed"][index];
        for counter in ["/payload_bytes/0", "/final_payload_bytes"] {
            let n = item.pointer_mut(counter).unwrap();
            *n = json!(n.as_u64().unwrap() - 1);
        }
    }
    assert!(repin(&shifted).is_err());
}

#[test]
fn first_failure_ends_the_comparison_without_suppressing_the_verdict() {
    let mut value = trace(1);
    assert!(repin(&value).is_err());
    value["timed"][1]["event"]["hold_ns"] = json!(LIMIT_NS + 1);
    let report = repin(&value).unwrap();
    assert_eq!(report["status"], "refuted");
    assert_eq!(report["pairs"].as_array().unwrap().len(), 1);
    assert_eq!(report["pairs"][0]["reasons"], json!(["refresh_invalid"]));
    assert_eq!(report["timed"][1]["reasons"], json!(["writer_hold"]));
    let mut both = trace(2);
    for i in [0, 2] {
        let mut swapped = both.clone();
        swapped["timed"].as_array_mut().unwrap().swap(i, i + 1);
        assert!(repin(&swapped).is_err());
    }
    both["timed"][2]["event"]["hold_ns"] = json!(LIMIT_NS + 1);
    let report = repin(&both).unwrap();
    assert_eq!(report["pairs"][0]["passed"], true);
    assert_eq!(report["pairs"][1]["passed"], false);
    both["timed"][1] = value["timed"][1].clone();
    assert!(repin(&both).is_err());
    both["timed"].as_array_mut().unwrap().pop();
    assert!(repin(&both).is_err());
}

#[test]
fn missing_slots_overlaps_and_impossible_publication_are_rejected() {
    rejects(&[
        ("/timed/0/acks/0/due_ns", json!(1)),
        ("/timed/0/acks/1/slot", json!(0)),
        ("/timed/0/acks/1/sequence", json!(4)),
        ("/timed/0/acks/0/slot", json!(SLOTS)),
        ("/timed/0/acks/1/sequence", json!(1204)),
        ("/timed/0/acks/1/issue_ns", json!(0)),
        ("/timed/0/acks/1/done_ns", json!(1)),
        ("/timed/0/acks/0/done_ns", json!(69)),
        ("/timed/0/acks/0/done_ns", json!(MAX_NS + 1)),
        ("/timed/0/acks/0/done_ns", json!(20_000_000)),
        ("/timed/0/acks/0/issue_ns", json!(100)),
    ]);
    let mut swapped = trace(2);
    swapped["timed"][0]["acks"][0]["sequence"] = json!(5);
    swapped["timed"][0]["acks"][1]["sequence"] = json!(4);
    assert!(repin(&swapped).is_err());
    let mut missing = trace(2);
    missing["timed"][0]["acks"].as_array_mut().unwrap().pop();
    assert!(repin(&missing).is_err());
}

#[test]
fn relative_limits_and_late_slots_are_charged_to_the_right_pair() {
    let mut value = trace(1);
    for item in &mut value["timed"][1]["acks"].as_array_mut().unwrap()[..13] {
        item["done_ns"] = json!(item["due_ns"].as_u64().unwrap() + 12_000_000);
    }
    let report = repin(&value).unwrap();
    assert_eq!(report["pairs"][0]["reasons"], json!(["added_p99"]));
    let mut value = trace(1);
    for slot in 1191..1200 {
        let item = &mut value["timed"][1]["acks"][slot];
        if slot == 1199 {
            item["issue_ns"] = json!(HORIZON_NS + 1_000_000);
        }
        item["done_ns"] = json!(HORIZON_NS + 1_000_000 + u64::from(slot == 1199));
    }
    let report = repin(&value).unwrap();
    assert_eq!(report["pairs"][0]["outstanding_delta"], 9);
    assert_eq!(
        report["pairs"][0]["reasons"],
        json!(["refresh_invalid", "added_outstanding"])
    );
    assert_eq!(report["timed"][1]["unissued"], 1);
    assert_eq!(report["timed"][1]["after_horizon_ns"], 1_000_001);
}

#[test]
fn a_slow_control_cannot_establish_a_win() {
    let mut value = trace(1);
    for ack in value["timed"][0]["acks"].as_array_mut().unwrap() {
        let due = ack["due_ns"].as_u64().unwrap();
        if ack["slot"].as_u64().unwrap() >= LANES as u64 {
            ack["issue_ns"] = json!(due + LIMIT_NS);
        }
        ack["done_ns"] = json!(due + LIMIT_NS + 1);
    }
    let report = repin(&value).unwrap();
    assert_eq!(report["status"], "refuted");
    assert_eq!(report["reasons"], json!(["control_invalid"]));
    assert_eq!(
        report["timed"][0]["reasons"],
        json!([
            "acknowledged_by_horizon",
            "unissued_slot_at_horizon",
            "scheduled_p99",
            "max_ack_gap"
        ])
    );
}
