use super::super::{PAGE_DECODED, PAGE_GAP_NS, PERIOD_NS, SYNC_BYTES, Walk};
use serde_json::{Value, json};

const STARTS: [u64; 4] = [1, 5, 6, 8];
const WIDTHS: [u64; 4] = [4, 1, 2, 1];

fn mask(block: u64) -> u64 {
    match block % 4 {
        0 | 2 => 0b1111,
        1 if block % 16 == 1 => 0b0101,
        1 => 0b1111,
        _ => 0b0001,
    }
}

fn key(block: u64, member: u64, joint: u64) -> String {
    let shape = block % 4;
    let p = if shape == 3 { 0 } else { member };
    let p = if shape == 2 && joint == 1 {
        (p + 1) % 4
    } else {
        p
    };
    let i = if shape == 3 && joint == 0
        || (shape == 1 && block % 16 == 1 && member == 1 && joint == 0)
    {
        0
    } else {
        member
    };
    let p = if i == 0 && member != 0 { 0 } else { p };
    format!("site/{:04}/x/{block}/{i}/{joint}", 1024 * p)
}

fn cohort_bytes(block: u64, member: u64, slot: u64) -> u64 {
    (0..2)
        .map(|joint| {
            format!(
                "mooring {slot} {} {}",
                key(block, member, joint),
                "abc ".repeat(64)
            )
            .len() as u64
        })
        .sum()
}

fn change_bytes(slot: u64) -> u64 {
    let mut sum = 0;
    for key in ["current".to_owned(), format!("lane/{}", slot % 17)] {
        sum += format!("mooring {slot} {key} {}", "abc ".repeat(64)).len() as u64;
    }
    sum
}

pub(super) fn build_groups(blocks: u64, service: u64) -> (Vec<[u64; 3]>, u64) {
    let mut groups = Vec::new();
    let mut total = 0u64;
    for block in 0..blocks {
        for slot in 0..4 {
            let first = block * 8 + STARTS[slot];
            let width = WIDTHS[slot];
            let due = (first + width - 2) * PERIOD_NS;
            let issue = due;
            let reply = issue + service;
            total += reply - issue;
            groups.push([first, issue, reply]);
        }
    }
    (groups, total)
}

pub(super) fn scheduled(groups: &[[u64; 3]]) -> Vec<(u64, u64)> {
    let mut writes = Vec::new();
    for (index, group) in groups.iter().enumerate() {
        let block = (index / 4) as u64;
        let slot = index % 4;
        let reply = group[2];
        if slot == 0 {
            let accepted = mask(block);
            for member in 0..4u64 {
                if accepted & (1 << member) != 0 {
                    let offer = block * 8 + member + 1;
                    writes.push((reply, cohort_bytes(block, member, offer)));
                }
            }
        } else if slot == 2 {
            writes.push((reply, change_bytes(block * 8 + 7)));
        }
    }
    writes
}

pub(super) fn commit_marks(writes: &[(u64, u64)], initial: u64) -> Vec<[u64; 2]> {
    writes
        .iter()
        .enumerate()
        .map(|(index, &(reply, _))| [initial + index as u64 + 1, reply])
        .collect()
}

struct Small {
    walk: Walk,
    groups: Vec<[u64; 3]>,
    row: Value,
    new_bytes: u64,
    service: u64,
}

fn small_case() -> Small {
    let (groups, service) = build_groups(4, 1_000_000);
    let writes = scheduled(&groups);
    assert_eq!(writes.len(), 15);
    let commits = commit_marks(&writes, 4);
    let new_bytes: u64 = writes.iter().map(|&(_, bytes)| bytes).sum();
    let mut pages = vec![[0, 1_000_000, 4, 2, 4, 2, 2, 1024]];
    let mut cursor = 4u64;
    let mut next = 0usize;
    for block in 0..4u64 {
        let accepted = mask(block).count_ones() as usize;
        let reply = groups[(block * 4) as usize][2];
        let mut logical = 0;
        for _ in 0..accepted {
            logical += writes[next].1;
            next += 1;
        }
        let target = 4 + next as u64;
        pages.push([
            reply,
            reply + 1_000_000,
            target,
            cursor,
            target,
            (accepted * 2) as u64,
            logical,
            8192,
        ]);
        cursor = target;
        let reply = groups[(block * 4 + 2) as usize][2];
        let aux = writes[next].1;
        next += 1;
        let target = 4 + next as u64;
        pages.push([
            reply,
            reply + 1_000_000,
            target,
            cursor,
            target,
            2,
            aux,
            8192,
        ]);
        cursor = target;
    }
    assert_eq!(next, writes.len());
    assert_eq!(cursor, 19);
    let bytes = 3 * SYNC_BYTES + 12_345;
    let steps = vec![
        [SYNC_BYTES, 10_000_000, 12_000_000],
        [2 * SYNC_BYTES, 20_000_000, 23_000_000],
        [3 * SYNC_BYTES, 40_000_000, 45_000_000],
    ];
    let walk = Walk {
        lane: "Separate".to_owned(),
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
        "completion_ns": 510_000_000u64,
        "copy_bytes": bytes,
        "head": 19,
        "events": 4 + 15 * 2,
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
    assert!(walk.analyze_convoy(groups, row).is_err());
}

#[test]
fn small_convoy_walk_has_exact_metrics_and_schema() {
    let case = small_case();
    let report = case.walk.analyze_convoy(&case.groups, &case.row).unwrap();
    assert_eq!(report["audit_met"], true);
    assert_eq!(report["end_debt"], 0);
    assert_eq!(report["live_debt"], 0);
    assert_eq!(report["peak_lag"], 4);
    assert_eq!(report["max_age_ns"], 1_000_000);
    assert_eq!(report["through"], 19);
    assert_eq!(report["pages"], 9);
    assert_eq!(report["audit_ns"], 9_000_000);
    assert_eq!(report["occupancy_ns"], 16_000_000);
    assert_eq!(report["steps"], 3);
    assert_eq!(report["step_ns"], 10_000_000);
    assert_eq!(report["max_step_ns"], 5_000_000);
    assert_eq!(report["drain_ns"], 0);
    assert_eq!(report["lane"], "Separate");
    assert_eq!(report["horizon_ns"], 512_000_000u64);
    assert_eq!(report["full_head"], 19);
    assert_eq!(report["live_head"], 19);
    assert_eq!(report["applied_head"], 19);
    assert_eq!(report["credited_pages"], 9);
    assert_eq!(report["late_pages"], 0);
    assert_eq!(report["service_ns"], case.service);
    assert_eq!(report["events"], 32);
    assert_eq!(report["logical_bytes"], 2 + case.new_bytes);
    assert_eq!(report["decoded_bytes"], 1024 + 8 * 8192);
    assert_eq!(report["copy_bytes"], 3 * SYNC_BYTES + 12_345);
    assert_eq!(report["end_met"], true);
    assert_eq!(report["peak_met"], true);
    assert_eq!(report["age_met"], true);
    assert_eq!(report.as_object().unwrap().len(), 28);
    assert!(case.walk.analyze(&case.groups, &case.row).is_err());
}

#[test]
fn save_time_row_without_final_info_still_analyzes_convoy() {
    let mut case = small_case();
    let full = case.walk.analyze_convoy(&case.groups, &case.row).unwrap();
    let object = case.row.as_object_mut().unwrap();
    object.remove("logical");
    object.remove("head");
    object.remove("events");
    assert_eq!(
        case.walk.analyze_convoy(&case.groups, &case.row).unwrap(),
        full
    );
}

#[test]
fn malformed_convoy_walk_and_groups_are_rejected() {
    let case = small_case();
    let mut walk = small_case().walk;
    walk.lane = "Inline".to_owned();
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.commits.pop();
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.commits[0][0] += 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.commits[0][1] += 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.warm_events += 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.warm_bytes += 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.warm_pages = 0;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.initial = 5;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.seed = 0;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.pages.remove(0);
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.pages.pop();
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.pages[1][3] = walk.pages[0][4] - 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.pages[0][6] += 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.pages[0][5] += 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.pages[0][7] = 0;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.pages[0][7] = PAGE_DECODED + 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.pages[0][2] = 5;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.pages[1][0] = 90_000_000;
    walk.pages[1][1] = 91_000_000;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.pages[0][1] = walk.pages[1][0] + 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.pages[1][1] = walk.pages[1][0] - 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.pages[1][4] = walk.pages[1][3] - 1;
    rejected(&walk, &case.groups, &case.row);

    let mut walk = small_case().walk;
    walk.pages[2][0] += PAGE_GAP_NS;
    rejected(&walk, &case.groups, &case.row);

    let mut groups = case.groups.clone();
    groups.pop();
    rejected(&case.walk, &groups, &case.row);

    let mut groups = case.groups.clone();
    groups[0][0] += 1;
    rejected(&case.walk, &groups, &case.row);

    let mut groups = case.groups.clone();
    groups[0][1] -= 1;
    rejected(&case.walk, &groups, &case.row);

    let mut groups = case.groups.clone();
    groups[0][2] = groups[0][1].saturating_sub(1);
    rejected(&case.walk, &groups, &case.row);

    let mut groups = case.groups.clone();
    groups[4][1] = groups[3][2] - 1;
    rejected(&case.walk, &groups, &case.row);

    let mut row = small_case().row;
    row["service_ns"] = json!(case.service + 1);
    rejected(&case.walk, &case.groups, &row);

    let mut row = small_case().row;
    row["logical"] = json!(row["logical"].as_u64().unwrap() + 1);
    rejected(&case.walk, &case.groups, &row);

    let mut row = small_case().row;
    row["head"] = json!(20);
    rejected(&case.walk, &case.groups, &row);

    let mut row = small_case().row;
    row["events"] = json!(35);
    rejected(&case.walk, &case.groups, &row);

    let mut case = small_case();
    case.walk.steps.pop();
    rejected(&case.walk, &case.groups, &case.row);

    let mut case = small_case();
    case.walk.steps[0][0] += 1;
    rejected(&case.walk, &case.groups, &case.row);

    let mut case = small_case();
    case.row["copy_start_ns"] = json!(11_000_000);
    rejected(&case.walk, &case.groups, &case.row);

    let mut case = small_case();
    case.walk.steps[0][2] = case.walk.steps[1][1] + 1;
    rejected(&case.walk, &case.groups, &case.row);

    let mut case = small_case();
    case.row["completion_ns"] = json!(44_000_000);
    rejected(&case.walk, &case.groups, &case.row);
}

#[test]
fn late_convoy_page_earns_no_credit_and_bounds_drain() {
    let mut case = small_case();
    case.walk.pages[8][1] = 600_000_000;
    let report = case.walk.analyze_convoy(&case.groups, &case.row).unwrap();
    assert_eq!(report["applied_head"], 18);
    assert_eq!(report["live_head"], 19);
    assert_eq!(report["live_debt"], 1);
    assert_eq!(report["end_debt"], 1);
    assert_eq!(report["peak_lag"], 4);
    assert_eq!(report["max_age_ns"], 31_000_000);
    assert_eq!(report["drain_ns"], 88_000_000);
    assert_eq!(report["late_pages"], 1);
    assert_eq!(report["credited_pages"], 8);
    assert_eq!(report["audit_met"], true);
}
