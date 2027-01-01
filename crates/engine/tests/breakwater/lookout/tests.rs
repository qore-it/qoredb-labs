use super::*;
use serde_json::{Value, json};

fn payload_bytes(slot: u64) -> u64 {
    let mut sum = 0;
    for key in ["current".to_owned(), format!("lane/{}", slot % 17)] {
        sum += format!("mooring {slot} {key} {}", "abc ".repeat(64)).len() as u64;
    }
    sum
}

type Schedule = (Vec<[u64; 3]>, Vec<(u64, u64)>, u64);
fn build_groups(offers: u64, service: u64) -> Schedule {
    let blocks = offers / 8;
    let mut groups = Vec::new();
    let mut scheduled = Vec::new();
    let mut total = 0u64;
    for block in 0..blocks {
        for slot in 0..5 {
            let first = block * 8 + STARTS[slot];
            let width = WIDTHS[slot];
            let due = (first + width - 2) * PERIOD_NS;
            let issue = due;
            let reply = issue + service;
            total += reply - issue;
            groups.push([first, issue, reply]);
            if matches!(first % 8, 1 | 3 | 6) {
                let position = (first..first + width)
                    .find(|p| matches!(p % 8, 1 | 4 | 7))
                    .unwrap();
                scheduled.push((position, reply));
            }
        }
    }
    (groups, scheduled, total)
}

struct Small {
    walk: Walk,
    groups: Vec<[u64; 3]>,
    row: Value,
    new_bytes: u64,
    service: u64,
}

fn small_case(lane: &str) -> Small {
    let (groups, scheduled, service) = build_groups(32, 1_000_000);
    let slots: Vec<u64> = scheduled.iter().map(|&(slot, _)| slot).collect();
    let commits: Vec<[u64; 2]> = scheduled
        .iter()
        .enumerate()
        .map(|(index, &(_, reply))| [5 + index as u64, reply])
        .collect();
    let new_bytes: u64 = slots.iter().map(|&slot| payload_bytes(slot)).sum();
    let mut pages = vec![[0, 1_000_000, 4, 2, 4, 2, 2, 1024]];
    let mut cursor = 4;
    for (index, &(slot, reply)) in scheduled.iter().enumerate() {
        let sequence = 5 + index as u64;
        pages.push([
            reply,
            reply + 1_000_000,
            sequence,
            cursor,
            sequence,
            2,
            payload_bytes(slot),
            1024,
        ]);
        cursor = sequence;
    }
    let bytes = 3 * SYNC_BYTES + 12_345;
    let steps = vec![
        [SYNC_BYTES, 10_000_000, 12_000_000],
        [2 * SYNC_BYTES, 20_000_000, 23_000_000],
        [3 * SYNC_BYTES, 40_000_000, 45_000_000],
    ];
    let walk = Walk {
        lane: lane.to_owned(),
        initial: 4,
        seed: 2,
        warm_ns: 1_000_000,
        warm_pages: 1,
        warm_events: 2,
        warm_bytes: 2,
        commits,
        pages,
        steps,
    };
    let row = json!({
        "logical": 4 + new_bytes,
        "service_ns": service,
        "copy_start_ns": 0,
        "completion_ns": 510_000_000,
        "copy_bytes": bytes,
        "head": 16,
        "events": 4 + 12 * 2
    });
    Small {
        walk,
        groups,
        row,
        new_bytes,
        service,
    }
}

fn rejected(walk: &Walk, groups: &[[u64; 3]], row: &Value) {
    assert!(walk.analyze(groups, row).is_err());
}

#[test]
fn small_correct_evidence_has_exact_metrics() {
    for (lane, occupancy) in [("Separate", 20_000_000), ("Inline", 33_000_000)] {
        let case = small_case(lane);
        let report = case.walk.analyze(&case.groups, &case.row).unwrap();
        assert_eq!(report["audit_met"], true);
        assert_eq!(report["end_debt"], 0);
        assert_eq!(report["live_debt"], 0);
        assert_eq!(report["peak_lag"], 2);
        assert_eq!(report["max_age_ns"], 1_000_000);
        assert_eq!(report["through"], 16);
        assert_eq!(report["pages"], 13);
        assert_eq!(report["audit_ns"], 13_000_000);
        assert_eq!(report["occupancy_ns"], occupancy);
        assert_eq!(report["steps"], 3);
        assert_eq!(report["step_ns"], 10_000_000);
        assert_eq!(report["max_step_ns"], 5_000_000);
        assert_eq!(report["drain_ns"], 0);
        assert_eq!(report["applied_head"], 16);
        assert_eq!(report["late_pages"], 0);
    }
}

#[test]
fn save_time_row_without_final_info_still_analyzes() {
    let mut case = small_case("Separate");
    let full = case.walk.analyze(&case.groups, &case.row).unwrap();
    let object = case.row.as_object_mut().unwrap();
    object.remove("logical");
    object.remove("head");
    object.remove("events");
    assert_eq!(case.walk.analyze(&case.groups, &case.row).unwrap(), full);
}

#[test]
fn malformed_small_walk_is_rejected() {
    let mut case = small_case("Separate");
    let mut walk = small_case("Separate").walk;
    walk.pages.remove(0);
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.pages.pop();
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.pages[1][3] = walk.pages[0][4] - 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.pages[1][3] = walk.pages[0][4] + 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.pages[0][6] += 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.pages[0][5] += 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.pages[0][7] = 0;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.pages[0][7] = PAGE_DECODED + 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.pages[0][2] = 5;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.pages[1][0] = walk.pages[0][0] + PAGE_GAP_NS - 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.pages[0][1] = walk.pages[1][0] + 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.pages[1][1] = walk.pages[1][0] - 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.commits[0][1] += 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.commits[1][0] += 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.commits.pop();
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.warm_events += 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.warm_bytes += 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.warm_pages = 0;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.initial = 5;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.lane = "Elsewhere".to_owned();
    rejected(&walk, &case.groups, &case.row);

    let mut groups = case.groups.clone();
    groups[1][0] += 1;
    rejected(&case.walk, &groups, &case.row);

    let mut groups = case.groups.clone();
    groups[0][2] = groups[0][1].saturating_sub(1);
    rejected(&case.walk, &groups, &case.row);

    let mut groups = case.groups.clone();
    groups[0][1] = 0;
    rejected(&case.walk, &groups, &case.row);

    let mut groups = case.groups.clone();
    groups[1][1] = groups[0][2] - 1;
    rejected(&case.walk, &groups, &case.row);

    case.row["service_ns"] = json!(case.service + 1);
    rejected(&case.walk, &case.groups, &case.row);

    let mut row = small_case("Separate").row;
    row["logical"] = json!(row["logical"].as_u64().unwrap() + 1);
    rejected(&case.walk, &case.groups, &row);

    let mut row = small_case("Separate").row;
    row["copy_bytes"] = json!(SYNC_BYTES);
    rejected(&case.walk, &case.groups, &row);
}

#[test]
fn periodic_syncs_and_inline_overlap_are_checked() {
    let case = small_case("Separate");
    let mut walk = small_case("Separate").walk;
    walk.steps.pop();
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case("Separate").walk;
    walk.steps[0][0] += 1;
    rejected(&walk, &case.groups, &case.row);

    let mut row = small_case("Separate").row;
    row["copy_start_ns"] = json!(11_000_000);
    rejected(&case.walk, &case.groups, &row);

    let mut walk = small_case("Separate").walk;
    walk.steps[0][2] = walk.steps[1][1] + 1;
    rejected(&walk, &case.groups, &case.row);

    let mut row = small_case("Separate").row;
    row["completion_ns"] = json!(44_000_000);
    rejected(&case.walk, &case.groups, &row);

    let inline = small_case("Inline");
    let mut walk = small_case("Inline").walk;
    walk.pages[0][1] = 17_000_000;
    walk.pages[1][0] = 17_000_000;
    walk.pages[1][1] = 18_000_000;
    rejected(&walk, &inline.groups, &inline.row);
    let mut separate = walk;
    separate.lane = "Separate".to_owned();
    assert!(separate.analyze(&inline.groups, &inline.row).is_ok());
}

#[test]
fn late_pages_earn_no_credit_and_drain_is_bounded() {
    let mut walk = small_case("Separate").walk;
    walk.pages[12][1] = 600_000_000;
    let case = small_case("Separate");
    let report = walk.analyze(&case.groups, &case.row).unwrap();
    assert_eq!(report["applied_head"], 15);
    assert_eq!(report["live_debt"], 1);
    assert_eq!(report["end_debt"], 1);
    assert_eq!(report["max_age_ns"], 31_000_000);
    assert_eq!(report["peak_lag"], 2);
    assert_eq!(report["drain_ns"], 88_000_000);
    assert_eq!(report["late_pages"], 1);
    assert_eq!(report["audit_met"], true);
}

#[test]
fn late_operation_splits_end_and_live_debt() {
    let mut case = small_case("Separate");
    case.groups[18][2] = 520_000_000;
    case.groups[19][1] = 520_000_000;
    case.groups[19][2] = 521_000_000;
    case.walk.commits[11][1] = 520_000_000;
    case.walk.pages[12][0] = 520_000_000;
    case.walk.pages[12][1] = 521_000_000;
    case.service = case.groups.iter().map(|group| group[2] - group[1]).sum();
    case.row["service_ns"] = json!(case.service);
    let report = case.walk.analyze(&case.groups, &case.row).unwrap();
    assert_eq!(report["applied_head"], 15);
    assert_eq!(report["live_head"], 15);
    assert_eq!(report["full_head"], 16);
    assert_eq!(report["live_debt"], 0);
    assert_eq!(report["end_debt"], 1);
    assert_eq!(report["peak_lag"], 2);
    assert_eq!(report["max_age_ns"], 1_000_000);
    assert_eq!(report["drain_ns"], 9_000_000);
    assert_eq!(report["audit_met"], true);
}

#[test]
fn late_drain_fails_the_end_debt_gate_only() {
    let mut case = small_case("Separate");
    let logical = 2 + case.new_bytes;
    case.walk.pages = vec![[512_000_000, 513_000_000, 16, 2, 16, 26, logical, 8192]];
    let report = case.walk.analyze(&case.groups, &case.row).unwrap();
    assert_eq!(report["applied_head"], 2);
    assert_eq!(report["end_debt"], 14);
    assert_eq!(report["live_debt"], 14);
    assert_eq!(report["peak_lag"], 14);
    assert_eq!(report["max_age_ns"], 512_000_000);
    assert_eq!(report["audit_ns"], 1_000_000);
    assert_eq!(report["drain_ns"], 1_000_000);
    assert_eq!(report["end_met"], false);
    assert_eq!(report["peak_met"], true);
    assert_eq!(report["age_met"], true);
    assert_eq!(report["audit_met"], false);
}

#[test]
fn scale_profile_logical_and_sync_counts_are_exact() {
    let (groups, scheduled, service) = build_groups(4096, 100_000);
    let slots: Vec<u64> = scheduled.iter().map(|&(slot, _)| slot).collect();
    let commits: Vec<[u64; 2]> = scheduled
        .iter()
        .enumerate()
        .map(|(index, &(_, reply))| [25_001 + index as u64, reply])
        .collect();
    let write_bytes: Vec<u64> = slots.iter().map(|&slot| payload_bytes(slot)).collect();
    let new_bytes: u64 = write_bytes.iter().sum();
    assert_eq!(write_bytes.len(), 1536);
    assert_eq!(new_bytes, 849_208);
    let mut pages = Vec::new();
    let mut cursor = 24_936u64;
    for index in 0..8u64 {
        let start = index * 8_000_000;
        let through = cursor + 8;
        pages.push([
            start,
            start + 1_000_000,
            25_000,
            cursor,
            through,
            32,
            32_000_000,
            32_000_000,
        ]);
        cursor = through;
    }
    for batch in 0..48usize {
        let first = batch * 32;
        let last = first + 32;
        let start = commits[last - 1][1];
        let target = commits[last - 1][0];
        let logical: u64 = write_bytes[first..last].iter().sum();
        pages.push([
            start,
            start + 1_000_000,
            target,
            cursor,
            target,
            64,
            logical,
            32_768,
        ]);
        cursor = target;
    }
    assert_eq!(cursor, 26_536);
    let logical = 25_000 * 4_000_000 + new_bytes;
    assert_eq!(logical, 100_000_849_208);
    let bytes = 26_844_598_272u64;
    let steps: Vec<[u64; 3]> = (1..=400u64)
        .map(|index| {
            let start = (index - 1) * 50_000_000;
            [index * SYNC_BYTES, start, start + 1_000_000]
        })
        .collect();
    let walk = Walk {
        lane: "Separate".to_owned(),
        initial: 25_000,
        seed: 64,
        warm_ns: 30_000_000_000,
        warm_pages: 3_117,
        warm_events: 99_744,
        warm_bytes: 99_744_000_000,
        commits,
        pages,
        steps,
    };
    let row = json!({
        "logical": logical,
        "service_ns": service,
        "copy_start_ns": 0,
        "completion_ns": 60_000_000_000u64,
        "copy_bytes": bytes,
        "head": 26_536,
        "events": 25_000 * 4 + 1536 * 2
    });
    let report = walk.analyze(&groups, &row).unwrap();
    assert_eq!(report["audit_met"], true);
    assert_eq!(report["end_debt"], 0);
    assert_eq!(report["live_debt"], 0);
    assert_eq!(report["peak_lag"], 64);
    assert_eq!(report["through"], 26_536);
    assert_eq!(report["pages"], 56);
    assert_eq!(report["audit_ns"], 56_000_000);
    assert_eq!(report["occupancy_ns"], service);
    assert_eq!(report["steps"], 400);
    assert_eq!(report["step_ns"], 400_000_000);
    assert_eq!(report["max_step_ns"], 1_000_000);
    assert_eq!(report["drain_ns"], 0);
    let age = report["max_age_ns"].as_u64().unwrap();
    assert!(age > 0 && age < MAX_AGE_NS);
}
