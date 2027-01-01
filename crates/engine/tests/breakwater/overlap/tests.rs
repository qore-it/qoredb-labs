use super::*;
use serde_json::{Value, json};

const MIB: u64 = COPY_BUFFER;
const TICK: u64 = PACE_TICK_NS;
const SYNC: u64 = SYNC_BYTES;
const PERIOD: u64 = PERIOD_NS;
const OFFERS: u64 = 32;
const BYTES: u64 = 3 * SYNC;

struct Case {
    flow: Flow,
    steps: Vec<[u64; 3]>,
    receiver: [u64; 4],
    row: Value,
}

fn through_writes(writes: &[[u64; 2]], at: u64) -> u64 {
    writes
        .iter()
        .rev()
        .find(|write| write[1] <= at)
        .map_or(0, |write| write[0])
}

fn make_row(
    mode: &str,
    writes: &[[u64; 2]],
    copy_start: u64,
    completion: u64,
    copy_bytes: u64,
    offers: u64,
) -> Value {
    let mut checkpoints = Vec::new();
    for k in 1..=8u64 {
        let due = offers / 8 * k;
        let submitted = through_writes(writes, due * PERIOD);
        checkpoints.push(json!([due, 0u64, 0u64, submitted]));
    }
    json!({
        "mode": mode,
        "copy_start_ns": copy_start,
        "completion_ns": completion,
        "copy_bytes": copy_bytes,
        "in_window_bytes": through_writes(writes, offers * PERIOD),
        "checkpoints": checkpoints,
        "clock": {"offers": offers},
    })
}

fn receiver_after(last: u64) -> [u64; 4] {
    let start = last + 1_000_000;
    [
        start,
        start + 2_000_000,
        start + 3_000_000,
        start + 5_000_000,
    ]
}

fn paced_writes(bytes: u64) -> Vec<[u64; 2]> {
    let chunks = bytes / MIB;
    (1..=chunks)
        .map(|k| [k * MIB, 1_000 + (k - 1) * TICK])
        .collect()
}

fn refresh_paced(case: &mut Case, copy_bytes: u64) {
    let completion = case.receiver[3] + 1_000_000;
    case.row = make_row(
        "Paced",
        &case.flow.writes,
        0,
        completion,
        copy_bytes,
        OFFERS,
    );
}

fn rejected(case: &Case) {
    assert!(
        case.flow
            .analyze(&case.steps, case.receiver, &case.row)
            .is_err()
    );
}

fn accepted(case: &Case) -> Value {
    case.flow
        .analyze(&case.steps, case.receiver, &case.row)
        .unwrap()
}

fn deferred_case() -> Case {
    let copy_start = OFFERS * PERIOD;
    let writes: Vec<_> = (1..=BYTES / MIB)
        .map(|k| [k * MIB, copy_start + k * 1_000])
        .collect();
    let receiver = receiver_after(writes.last().unwrap()[1]);
    let completion = receiver[3] + 1_000_000;
    let row = make_row("Alone", &writes, copy_start, completion, BYTES, OFFERS);
    Case {
        flow: Flow {
            policy: "Deferred".into(),
            writes,
            waits: vec![],
        },
        steps: vec![],
        receiver,
        row,
    }
}

fn end_case() -> Case {
    let writes = paced_writes(BYTES);
    let receiver = receiver_after(writes.last().unwrap()[1]);
    let completion = receiver[3] + 1_000_000;
    let row = make_row("Paced", &writes, 0, completion, BYTES, OFFERS);
    Case {
        flow: Flow {
            policy: "End".into(),
            writes,
            waits: vec![],
        },
        steps: vec![],
        receiver,
        row,
    }
}

fn serial_case() -> Case {
    let mut writes = Vec::new();
    let mut steps = Vec::new();
    let mut at = 1_000u64;
    for k in 1..=BYTES / MIB {
        writes.push([k * MIB, at]);
        if k % 64 == 0 {
            let start = at + 1_000;
            let end = start + 5_000_000;
            steps.push([k * MIB, start, end]);
            at = end + 1_000;
        } else {
            at += TICK;
        }
    }
    let receiver = receiver_after(steps.last().unwrap()[2]);
    let completion = receiver[3] + 1_000_000;
    let row = make_row("Paced", &writes, 0, completion, BYTES, OFFERS);
    Case {
        flow: Flow {
            policy: "Serial".into(),
            writes,
            waits: vec![],
        },
        steps,
        receiver,
        row,
    }
}

fn overlap_case() -> Case {
    let mut writes = Vec::new();
    let mut steps = Vec::new();
    let mut waits = Vec::new();
    let mut at = 1_000u64;
    for k in 1..=BYTES / MIB {
        writes.push([k * MIB, at]);
        if k == 64 {
            let start = at + 1_000;
            steps.push([64 * MIB, start, start + 60_000_000]);
            at += TICK;
        } else if k == 128 {
            let wait_start = at + 100;
            let wait_end = wait_start + 10_000_000;
            waits.push([64 * MIB, wait_start, wait_end]);
            let start = wait_end + 10_000_000;
            steps.push([128 * MIB, start, start + 80_000_000]);
            at = wait_end + 1_000;
        } else if k == 192 {
            let wait_start = at + 100;
            let wait_end = wait_start + 5_000_000;
            waits.push([128 * MIB, wait_start, wait_end]);
            let start = wait_end + 5_000;
            let end = start + 50_000_000;
            steps.push([192 * MIB, start, end]);
            waits.push([192 * MIB, wait_end + 10_000_000, end + 1_000_000]);
        } else {
            at += TICK;
        }
    }
    let last = waits.last().unwrap()[2].max(steps.last().unwrap()[2]);
    let receiver = receiver_after(last);
    let completion = receiver[3] + 1_000_000;
    let row = make_row("Paced", &writes, 0, completion, BYTES, OFFERS);
    Case {
        flow: Flow {
            policy: "Overlap".into(),
            writes,
            waits,
        },
        steps,
        receiver,
        row,
    }
}

fn hole_case() -> Case {
    let mut chunks = vec![MIB; 63];
    chunks.extend([MIB / 2, MIB, MIB / 2]);
    let mut writes = Vec::new();
    let mut bytes = 0u64;
    let mut at = 1_000u64;
    for chunk in chunks {
        bytes += chunk;
        writes.push([bytes, at]);
        at += TICK;
    }
    let copy_bytes = 65 * MIB;
    assert_eq!(bytes, copy_bytes);
    let steps = vec![[SYNC, 300_000_000, 301_000_000]];
    let receiver = [400_000_000, 402_000_000, 403_000_000, 405_000_000];
    let row = make_row("Paced", &writes, 0, 406_000_000, copy_bytes, OFFERS);
    Case {
        flow: Flow {
            policy: "Serial".into(),
            writes,
            waits: vec![],
        },
        steps,
        receiver,
        row,
    }
}

#[test]
fn flow_schema_round_trips_and_denies_unknown_fields() {
    let flow = end_case().flow;
    let encoded = serde_json::to_string(&flow).unwrap();
    let decoded: Flow = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded.policy, "End");
    assert_eq!(decoded.writes.len(), BYTES as usize / MIB as usize);
    assert!(decoded.waits.is_empty());
    let mut value: Value = serde_json::from_str(&encoded).unwrap();
    value["extra"] = json!(true);
    assert!(serde_json::from_value::<Flow>(value).is_err());
}

#[test]
fn valid_policies_report_exact_bounded_metrics() {
    let case = deferred_case();
    let report = accepted(&case);
    assert_eq!(report["in_window_bytes"], 0);
    assert_eq!(report["peak_unconfirmed"], BYTES);
    assert_eq!(report["steps"], 0);
    assert_eq!(report["wait_ns"], 0);
    assert_eq!(report["overlapped_steps"], 0);

    let case = end_case();
    let report = accepted(&case);
    assert_eq!(report["in_window_bytes"], BYTES);
    assert_eq!(report["peak_unconfirmed"], BYTES);
    assert_eq!(report["steps"], 0);
    assert_eq!(report["step_ns"], 0);
    assert_eq!(report["wait_ns"], 0);
    assert_eq!(report["drain_ns"], 0);
    assert_eq!(report["final_ns"], 2_000_000);
    assert_eq!(report["finalization_ns"], 5_000_000);
    assert_eq!(report["publication_ns"], 2_000_000);

    let case = serial_case();
    let report = accepted(&case);
    assert_eq!(report["steps"], 3);
    assert_eq!(report["step_ns"], 15_000_000);
    assert_eq!(report["max_step_ns"], 5_000_000);
    assert_eq!(report["peak_unconfirmed"], 64 * MIB);
    assert_eq!(report["wait_ns"], 0);
    assert_eq!(report["overlapped_steps"], 0);

    let case = overlap_case();
    let report = accepted(&case);
    assert_eq!(report["steps"], 3);
    assert_eq!(report["step_ns"], 190_000_000);
    assert_eq!(report["max_step_ns"], 80_000_000);
    assert_eq!(report["wait_ns"], 56_005_000);
    assert_eq!(report["drain_ns"], 41_005_000);
    assert_eq!(report["peak_unconfirmed"], 128 * MIB);
    assert_eq!(report["overlapped_steps"], 2);
    assert_eq!(report["overlapped_bytes"], 71 * MIB);
    assert_eq!(report["final_ns"], 2_000_000);
}

#[test]
fn mismatches_order_holes_and_policy_errors_are_rejected() {
    let mut case = end_case();
    case.flow.policy = "Unknown".into();
    rejected(&case);

    let mut case = deferred_case();
    case.row["mode"] = json!("Paced");
    rejected(&case);

    let mut case = end_case();
    case.row["clock"]["offers"] = json!(64);
    rejected(&case);

    let mut case = end_case();
    case.row["copy_bytes"] = json!(BYTES + 1);
    rejected(&case);
    let mut case = end_case();
    case.row["in_window_bytes"] = json!(BYTES - 1);
    rejected(&case);
    let mut case = end_case();
    let submitted = case.row["checkpoints"][0][3].as_u64().unwrap();
    case.row["checkpoints"][0][3] = json!(submitted + 1);
    rejected(&case);
    let mut case = end_case();
    case.row["checkpoints"][0][0] = json!(3);
    rejected(&case);
    let mut case = end_case();
    case.row["checkpoints"]
        .as_array_mut()
        .unwrap()
        .pop()
        .unwrap();
    rejected(&case);

    let mut case = end_case();
    case.flow.writes.remove(1);
    refresh_paced(&mut case, BYTES);
    rejected(&case);
    let mut case = end_case();
    let first_at = case.flow.writes[0][1];
    case.flow.writes[1][1] = first_at;
    refresh_paced(&mut case, BYTES);
    rejected(&case);
    let mut case = end_case();
    case.flow.writes[1][1] = first_at + 1;
    refresh_paced(&mut case, BYTES);
    rejected(&case);

    let mut case = end_case();
    case.receiver[1] = case.receiver[0] - 1;
    rejected(&case);
    let mut case = end_case();
    let last = case.flow.writes.last().unwrap()[1];
    case.receiver[0] = last - 1;
    rejected(&case);

    let mut case = end_case();
    case.steps.push([SYNC, 1_000, 2_000]);
    rejected(&case);
    let mut case = serial_case();
    case.flow.waits.push([SYNC, 1_000, 2_000]);
    rejected(&case);

    let mut case = serial_case();
    case.steps.pop();
    rejected(&case);
    let mut case = serial_case();
    case.steps[0][0] = 65 * MIB;
    rejected(&case);
    let mut case = serial_case();
    let write64 = case.flow.writes[63][1];
    case.steps[0][1] = write64 - 1;
    rejected(&case);
    let mut case = serial_case();
    let sync_end = case.steps[0][2];
    case.flow.writes[64][1] = sync_end - 1;
    refresh_paced(&mut case, BYTES);
    rejected(&case);
    let mut case = serial_case();
    let receiver_start = case.receiver[0] + 1;
    case.steps[0][2] = receiver_start;
    rejected(&case);

    let mut case = overlap_case();
    case.flow.waits.pop();
    rejected(&case);
    let mut case = overlap_case();
    case.flow.waits[0][0] = 128 * MIB;
    rejected(&case);
    let mut case = overlap_case();
    let next_boundary = case.flow.writes[127][1];
    case.flow.waits[0][1] = next_boundary - 1;
    rejected(&case);
    let mut case = overlap_case();
    let wait_end = case.flow.waits[0][2];
    case.flow.writes[128][1] = wait_end - 1;
    refresh_paced(&mut case, BYTES);
    rejected(&case);
    let mut case = overlap_case();
    let wait_end = case.flow.waits[0][2];
    case.steps[1][1] = wait_end - 1;
    rejected(&case);
    let mut case = overlap_case();
    let sync_end = case.steps[2][2];
    case.flow.waits[2][2] = sync_end - 1;
    rejected(&case);

    rejected(&hole_case());
}

#[test]
fn boundary_and_endpoint_timings_are_exact() {
    let mut case = overlap_case();
    let reached = case.flow.writes[127][1];
    case.flow.waits[0][1] = reached;
    let report = accepted(&case);
    assert_eq!(report["wait_ns"], 56_005_100);
    let mut case = overlap_case();
    case.flow.waits[0][1] = reached - 1;
    rejected(&case);

    let mut case = overlap_case();
    let wait_end = case.flow.waits[0][2];
    case.flow.writes[128][1] = wait_end;
    refresh_paced(&mut case, BYTES);
    accepted(&case);
    let mut case = overlap_case();
    case.flow.writes[128][1] = wait_end - 1;
    refresh_paced(&mut case, BYTES);
    rejected(&case);

    let mut case = overlap_case();
    case.steps[0][1] = case.flow.writes[64][1];
    let report = accepted(&case);
    assert_eq!(report["overlapped_steps"], 2);
    assert_eq!(report["overlapped_bytes"], 70 * MIB);

    let mut case = end_case();
    let last = case.flow.writes.last().unwrap()[1];
    case.receiver[0] = last;
    accepted(&case);

    let write64 = serial_case().flow.writes[63][1];
    let mut case = serial_case();
    case.steps[0][1] = write64;
    accepted(&case);
    let mut case = serial_case();
    case.steps[0][1] = write64 - 1;
    rejected(&case);
    let mut case = serial_case();
    let sync_end = case.steps[0][2];
    case.flow.writes[64][1] = sync_end;
    refresh_paced(&mut case, BYTES);
    accepted(&case);
    let mut case = serial_case();
    case.flow.writes[64][1] = sync_end - 1;
    refresh_paced(&mut case, BYTES);
    rejected(&case);

    let mut case = overlap_case();
    let wait_end = case.flow.waits[0][2];
    case.steps[1][1] = wait_end;
    accepted(&case);
    let mut case = overlap_case();
    case.steps[1][1] = wait_end - 1;
    rejected(&case);
    let mut case = overlap_case();
    let sync_end = case.steps[2][2];
    case.flow.waits[2][2] = sync_end;
    accepted(&case);
    let mut case = overlap_case();
    case.flow.waits[2][2] = sync_end - 1;
    rejected(&case);
}

#[test]
fn overflowing_totals_return_errors() {
    let copy_bytes = 2 * SYNC;
    let writes = paced_writes(copy_bytes);
    let steps = vec![
        [SYNC, writes[63][1], u64::MAX],
        [2 * SYNC, writes[127][1], u64::MAX],
    ];
    let row = make_row("Paced", &writes, 0, u64::MAX, copy_bytes, OFFERS);
    let flow = Flow {
        policy: "Overlap".into(),
        writes,
        waits: vec![[SYNC, 0, 0], [2 * SYNC, 0, 0]],
    };
    assert!(flow.analyze(&steps, [u64::MAX; 4], &row).is_err());

    let writes = paced_writes(2 * SYNC);
    let steps = vec![
        [SYNC, writes[63][1], writes[63][1] + 1_000],
        [2 * SYNC, writes[127][1], writes[127][1] + 1_000],
    ];
    let row = make_row("Paced", &writes, 0, u64::MAX, 2 * SYNC, OFFERS);
    let flow = Flow {
        policy: "Overlap".into(),
        writes,
        waits: vec![[SYNC, steps[1][1], u64::MAX], [2 * SYNC, 0, u64::MAX]],
    };
    assert!(flow.analyze(&steps, [u64::MAX; 4], &row).is_err());
}
