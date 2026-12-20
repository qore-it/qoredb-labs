use super::*;
use order::wave::{Shape, Step};
fn base(g: usize) -> u64 {
    1000 * g as u64
}
fn mark(member: u8) -> Value {
    json!({
        "member": member, "ledger_sequence": 0, "vote_bytes": 0, "installed": 0,
        "pending": 0, "proof_through": 0, "carried": 0, "folds": 0, "seals": 0,
        "open_handles": 0, "retired": 0, "retire_ns": 0
    })
}
fn steps() -> Vec<Step> {
    (0..WINDOW_COUNT)
        .map(|g| {
            let b = base(g);
            serde_json::from_value(json!({
                "inputs_ns": b + 100, "launched_ns": b + 200, "release_ns": b + 300,
                "ack_ns": b + 700, "read_ns": b + 900, "flushed_ns": b + 950,
                "end_ns": b + 1000, "tip": "", "decisions": null, "delivered": "",
                "members": [mark(0), mark(1)]
            }))
            .unwrap()
        })
        .collect()
}
fn totals(member: u8) -> Value {
    json!({
        "member": member, "ledger_end": 0, "ledger_bytes": 0, "ledger_growth": 0,
        "projection_growth": 0, "catalog_commits": 0, "owner_commits": 0,
        "installed": 0, "proof_through": 0, "folds": 0, "seals": 0,
        "active_files": [], "retired": 0, "retire_ns": 0
    })
}
fn wave_sample(shape: Shape, steps: Vec<Step>) -> order::wave::Sample {
    serde_json::from_value(json!({
        "case": {"repeat": 0, "path": "InlineSeal", "shape": shape},
        "wire_sha256": "0".repeat(64), "start_ns": 0, "steps": steps,
        "abandoned_ns": 0, "drained_ns": 3000, "reopen_ns": 1,
        "totals": [totals(0), totals(1)], "copies": [], "cuts": [], "recovered": [],
        "views_sha256": "", "reopened_views_sha256": "", "live_retries_sha256": "",
        "retry": null, "reopened_head": ""
    }))
    .unwrap()
}
fn dispatch_sample(
    case: order::dispatch::Case,
    history: order::wave::Sample,
    records: [String; 3],
) -> order::dispatch::Sample {
    serde_json::from_value(json!({
        "case": case, "history": history, "records": records,
        "launch_ns": 0, "ready_ns": 0, "elected_ns": 0, "cpu_ns": 1, "stopped_ns": 0,
        "rounds": [], "replay_begin_ns": 0, "replay_ready_ns": 0,
        "replay_end_ns": 0, "probes": []
    }))
    .unwrap()
}
fn page_value(record: &[u8]) -> Value {
    let len = u32::from_le_bytes(record[..4].try_into().unwrap()) as usize;
    serde_json::from_slice(&record[4..4 + len]).unwrap()
}
fn record_counts(record: &[u8], shape: Shape, g: usize) -> (u64, u64) {
    let page = page_value(record);
    let requests = page["requests"].as_array().unwrap();
    let follow = requests
        .iter()
        .filter(|entry| entry[4].as_str() == Some("Committed"))
        .map(|entry| entry[2].as_u64().unwrap())
        .sum();
    let point = match (shape, g) {
        (Shape::Reply, 0) => Some(0u64),
        (Shape::Reply, 1) => Some(16),
        _ => None,
    };
    let point_bytes = if let Some(key) = point {
        let keys = page["keys"].as_array().unwrap();
        let entry = keys
            .iter()
            .find(|entry| entry[0].as_u64() == Some(key))
            .unwrap();
        requests[entry[2].as_u64().unwrap() as usize][2]
            .as_u64()
            .unwrap()
    } else {
        0
    };
    (follow, point_bytes)
}
fn stamps(
    _domain: [u8; 16],
    shape: Shape,
    path: data::Path,
    records: &[Vec<u8>],
) -> [[data::Stamp; 3]; 2] {
    std::array::from_fn(|member| {
        std::array::from_fn(|g| {
            let record = &records[g];
            let (follow, point) = record_counts(record, shape, g);
            let indexed = path == data::Path::Index && member == 0;
            let routed = indexed && matches!((shape, g), (Shape::Reply, 0) | (Shape::Reply, 1));
            data::Stamp {
                member: member as u8,
                offered_at: 8 * g as u64,
                accepted_through: 8 * (g as u64 + 1),
                applied_through: 8 * (g as u64 + 1),
                body_bytes: (record.len() - RECORD_PAGE) as u64,
                body_sha256: sha256_hex(&record[RECORD_PAGE..]),
                page_sha256: sha256_hex(&record[..RECORD_PAGE]),
                record_sha256: sha256_hex(record),
                stage_ns: 1,
                bind_ns: 2,
                activate_ns: 3,
                points: u64::from(routed),
                follows: u64::from(indexed),
                point_bytes: if routed { point } else { 0 },
                follow_bytes: if indexed { follow } else { 0 },
            }
        })
    })
}
fn head(slot: u64) -> Value {
    json!({"slot": slot, "digest": "0".repeat(64), "policy": 0})
}
fn view(domain: [u8; 16], through: u64) -> Value {
    json!({
        "branch": 0, "policy": 0,
        "cut": {
            "domain": domain, "epoch": 1, "group": through, "through": through,
            "checkpoint": through + 2, "commitment": "0".repeat(64)
        }
    })
}
fn exchange(member: u8, call: Value, start: u64, finish: u64) -> Exchange {
    Exchange {
        start_ns: start,
        finish_ns: finish,
        request: json!({"member": member, "call": call}).to_string(),
        response: (member < 2).then(|| json!({"ok": true}).to_string()),
        vote: None,
        probing: None,
        cut: None,
    }
}
fn build_trace(domain: [u8; 16], shape: Shape) -> Vec<Exchange> {
    let mut trace = vec![];
    for g in 0..WINDOW_COUNT {
        let b = base(g);
        if shape == Shape::Reply && g >= 1 {
            let caller = g;
            let key = 16 * (caller - 1) as u64;
            trace.push(exchange(
                0,
                json!({"Observe": [
                    head(8 * caller as u64), 0, view(domain, 8 * caller as u64),
                    key, "Latest"
                ]}),
                b + 10,
                b + 20,
            ));
        }
        for member in 0..3u8 {
            let start = b + 210 + 20 * u64::from(member);
            trace.push(exchange(
                member,
                json!({"Offer": [head(8 * g as u64), "InlineSeal", []]}),
                start,
                start + 10,
            ));
        }
        for member in 0..2u8 {
            let start = b + 310 + 30 * u64::from(member);
            trace.push(exchange(
                member,
                json!({"Publish": [head(8 * g as u64), "token"]}),
                start,
                start + 20,
            ));
        }
        for member in 0..2u8 {
            let start = b + 370 + 30 * u64::from(member);
            trace.push(exchange(
                member,
                json!({"LearnRun": [head(8 * (g + 1) as u64), [0, 1]]}),
                start,
                start + 20,
            ));
        }
        trace.push(exchange(
            0,
            json!({"Read": [
                head(8 * (g + 1) as u64), 0,
                {"Follow": [
                    view(domain, 8 * g as u64),
                    view(domain, 8 * (g + 1) as u64), 8
                ]}
            ]}),
            b + 800,
            b + 820,
        ));
    }
    trace
}
fn build(
    domain: [u8; 16],
    shape: Shape,
    pending: bool,
    path: data::Path,
) -> (data::Sample, Vec<Exchange>) {
    let image = file::oracle::image(domain, shape).unwrap();
    assert_eq!(image.records.len(), WINDOW_COUNT);
    let records: [String; 3] = std::array::from_fn(|g| sha256_hex(&image.records[g]));
    let history = wave_sample(shape, steps());
    let case = order::dispatch::Case {
        repeat: 0,
        shape,
        pending,
        arm: order::dispatch::Arm::Resident,
    };
    let live = dispatch_sample(case, history, records);
    let sample = data::Sample {
        path,
        delivery: order::delivery::Sample {
            path: order::delivery::Path::Push,
            live,
            frames: vec![],
        },
        voters: stamps(domain, shape, path, &image.records),
    };
    (sample, build_trace(domain, shape))
}
fn copy_sample(sample: &data::Sample) -> data::Sample {
    serde_json::from_slice(&serde_json::to_vec(sample).unwrap()).unwrap()
}
fn copy_trace(trace: &[Exchange]) -> Vec<Exchange> {
    serde_json::from_slice(&serde_json::to_vec(trace).unwrap()).unwrap()
}
fn request_value(exchange: &Exchange) -> Value {
    serde_json::from_str(&exchange.request).unwrap()
}
fn find_phase(trace: &[Exchange], kind: &str, member: u8, window: usize) -> usize {
    let b = base(window);
    trace
        .iter()
        .position(|exchange| {
            let request = request_value(exchange);
            exchange.start_ns >= b
                && exchange.finish_ns <= b + 1000
                && request["member"].as_u64() == Some(u64::from(member))
                && request["call"].get(kind).is_some()
        })
        .unwrap()
}
fn find_observe(trace: &[Exchange], key: u64) -> usize {
    trace
        .iter()
        .position(|exchange| {
            request_value(exchange)["call"]
                .get("Observe")
                .and_then(Value::as_array)
                .is_some_and(|args| args.get(3).and_then(Value::as_u64) == Some(key))
        })
        .unwrap()
}
fn find_follow(trace: &[Exchange], window: usize) -> usize {
    let b = base(window);
    trace
        .iter()
        .position(|exchange| {
            exchange.start_ns >= b
                && exchange.finish_ns <= b + 1000
                && request_value(exchange)["call"]
                    .get("Read")
                    .and_then(Value::as_array)
                    .and_then(|args| args.get(2))
                    .and_then(|query| query.get("Follow"))
                    .is_some()
        })
        .unwrap()
}
fn set_member(trace: &mut [Exchange], index: usize, member: u8) {
    let mut request = request_value(&trace[index]);
    request["member"] = json!(member);
    trace[index].request = request.to_string();
}
fn mutate_call(trace: &mut [Exchange], index: usize, change: impl FnOnce(&mut Value)) {
    let mut request = request_value(&trace[index]);
    change(&mut request["call"]);
    trace[index].request = request.to_string();
}
fn reject_stamp(
    sample: &data::Sample,
    trace: &[Exchange],
    domain: [u8; 16],
    change: impl FnOnce(&mut data::Stamp),
) {
    let mut bad = copy_sample(sample);
    change(&mut bad.voters[0][0]);
    assert!(check(&bad, trace, domain).is_err());
}
fn reject_trace(
    sample: &data::Sample,
    trace: &[Exchange],
    domain: [u8; 16],
    change: impl FnOnce(&mut Vec<Exchange>),
) {
    let mut bad = copy_trace(trace);
    change(&mut bad);
    assert!(check(sample, &bad, domain).is_err());
}
#[test]
fn valid_guarded_reply_and_pending_controls_use_real_oracle_lengths() {
    let domain = [3; 16];
    for (shape, pending, path) in [
        (Shape::Guarded, false, data::Path::View),
        (Shape::Guarded, false, data::Path::Index),
        (Shape::Reply, false, data::Path::View),
        (Shape::Reply, false, data::Path::Index),
        (Shape::Reply, true, data::Path::View),
        (Shape::Reply, true, data::Path::Index),
    ] {
        let (sample, trace) = build(domain, shape, pending, path);
        check(&sample, &trace, domain).unwrap();
    }
    let guarded = file::oracle::image(domain, Shape::Guarded).unwrap();
    let reply = file::oracle::image(domain, Shape::Reply).unwrap();
    let (gf, gp) = record_counts(&guarded.records[0], Shape::Guarded, 0);
    let (rf, rp) = record_counts(&reply.records[0], Shape::Reply, 0);
    assert!(gf > 0 && gp == 0 && guarded.records[0].len() > RECORD_PAGE);
    assert!(rf > 0 && rp > 0 && rp < rf);
}
#[test]
fn guarded_control_excludes_noncommitted_follow_bytes_and_rejects_routed_points() {
    let domain = [6; 16];
    let image = file::oracle::image(domain, Shape::Guarded).unwrap();
    let page = page_value(&image.records[1]);
    let total: u64 = page["requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry[2].as_u64().unwrap())
        .sum();
    let (committed, point) = record_counts(&image.records[1], Shape::Guarded, 1);
    assert!(committed > 0 && committed < total && point == 0);
    let (sample, trace) = build(domain, Shape::Guarded, false, data::Path::Index);
    check(&sample, &trace, domain).unwrap();
    let mut bad = copy_sample(&sample);
    bad.voters[0][1].follow_bytes = total;
    assert!(check(&bad, &trace, domain).is_err());
    reject_stamp(&sample, &trace, domain, |stamp| stamp.points = 1);
}
#[test]
fn wrong_member_window_key_or_queried_cut_is_rejected() {
    let domain = [4; 16];
    let (sample, trace) = build(domain, Shape::Reply, false, data::Path::Index);
    reject_stamp(&sample, &trace, domain, |stamp| stamp.member = 1);
    reject_stamp(&sample, &trace, domain, |stamp| stamp.offered_at = 8);
    reject_trace(&sample, &trace, domain, |trace| {
        let offer = find_phase(trace, "Offer", 0, 0);
        set_member(trace, offer, 1);
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let publish = find_phase(trace, "Publish", 0, 0);
        set_member(trace, publish, 2);
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let observe = find_observe(trace, 0);
        set_member(trace, observe, 1);
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let observe = find_observe(trace, 0);
        mutate_call(trace, observe, |call| call["Observe"][3] = json!(16));
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let observe = find_observe(trace, 0);
        mutate_call(trace, observe, |call| {
            call["Observe"][2]["cut"]["through"] = json!(16);
            call["Observe"][2]["cut"]["group"] = json!(16);
            call["Observe"][2]["cut"]["checkpoint"] = json!(18);
        });
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let follow = find_follow(trace, 0);
        set_member(trace, follow, 1);
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let follow = find_follow(trace, 0);
        mutate_call(trace, follow, |call| {
            call["Read"][2]["Follow"][0]["cut"]["through"] = json!(16);
            call["Read"][2]["Follow"][0]["cut"]["group"] = json!(16);
            call["Read"][2]["Follow"][0]["cut"]["checkpoint"] = json!(18);
        });
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let follow = find_follow(trace, 0);
        trace[follow].start_ns += 1000;
        trace[follow].finish_ns += 1000;
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let follow = find_follow(trace, 0);
        trace.remove(follow);
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let observe = find_observe(trace, 0);
        trace[observe].start_ns += 1000;
        trace[observe].finish_ns += 1000;
    });
}
#[test]
fn timings_ordering_and_counts_are_exact() {
    let domain = [5; 16];
    let (sample, trace) = build(domain, Shape::Reply, false, data::Path::Index);
    let changes: [fn(&mut data::Stamp); 14] = [
        |stamp| stamp.stage_ns = 0,
        |stamp| stamp.stage_ns = 100,
        |stamp| stamp.bind_ns = 0,
        |stamp| stamp.bind_ns = 100,
        |stamp| stamp.activate_ns = 0,
        |stamp| stamp.activate_ns = 100,
        |stamp| stamp.points += 1,
        |stamp| stamp.follows += 1,
        |stamp| stamp.point_bytes += 1,
        |stamp| stamp.follow_bytes += 1,
        |stamp| stamp.body_bytes += 1,
        |stamp| stamp.body_sha256 = "f".repeat(64),
        |stamp| stamp.page_sha256 = "f".repeat(64),
        |stamp| stamp.record_sha256 = "f".repeat(64),
    ];
    for change in changes {
        reject_stamp(&sample, &trace, domain, change);
    }
    let mut bad = copy_sample(&sample);
    bad.voters[1][0].follows = 1;
    assert!(check(&bad, &trace, domain).is_err());
    let (view_sample, view_trace) = build(domain, Shape::Reply, false, data::Path::View);
    check(&view_sample, &view_trace, domain).unwrap();
    reject_stamp(&view_sample, &view_trace, domain, |stamp| stamp.follows = 1);
    reject_trace(&sample, &trace, domain, |trace| {
        let offer = find_phase(trace, "Offer", 0, 0);
        trace[offer].finish_ns = 301;
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let publish = find_phase(trace, "Publish", 0, 0);
        trace[publish].start_ns = 299;
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let learn = find_phase(trace, "LearnRun", 0, 0);
        trace[learn].start_ns = 325;
        trace[learn].finish_ns = 335;
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let learn = find_phase(trace, "LearnRun", 0, 0);
        trace[learn].start_ns = 690;
        trace[learn].finish_ns = 701;
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let follow = find_follow(trace, 0);
        trace[follow].start_ns = 650;
        trace[follow].finish_ns = 660;
    });
}
#[test]
fn malformed_or_truncated_evidence_is_rejected_without_panicking() {
    let domain = [7; 16];
    let (sample, trace) = build(domain, Shape::Reply, false, data::Path::Index);
    assert!(check(&sample, &[], domain).is_err());
    reject_trace(&sample, &trace, domain, |trace| {
        trace[0].request = "not json".into();
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let mut request = request_value(&trace[0]);
        request.as_object_mut().unwrap().remove("member");
        trace[0].request = request.to_string();
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let before = trace[0].start_ns.saturating_sub(1);
        trace[0].finish_ns = before;
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let observe = find_observe(trace, 0);
        mutate_call(trace, observe, |call| call["Observe"] = json!([]));
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let follow = find_follow(trace, 0);
        mutate_call(trace, follow, |call| call["Read"] = json!([]));
    });
    reject_trace(&sample, &trace, domain, |trace| {
        let observe = find_observe(trace, 0);
        mutate_call(trace, observe, |call| {
            call["Observe"][2]["cut"]["domain"] =
                json!([9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9]);
        });
    });
    let mut bad = copy_sample(&sample);
    bad.delivery.live.history.steps.truncate(2);
    assert!(check(&bad, &trace, domain).is_err());
    let mut bad = copy_sample(&sample);
    bad.delivery.live.history.steps[0].ack_ns = 10;
    assert!(check(&bad, &trace, domain).is_err());
}
