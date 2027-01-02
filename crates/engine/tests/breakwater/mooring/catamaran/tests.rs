use super::super::convoy::model;
use super::super::{fairway, protocol};
use super::{banks, publication, verdict};
use serde_json::{Value, json};

fn bank(slot: usize, serial: u64, prev: &str, payload: &[u8]) -> Vec<u8> {
    let mut raw = vec![0u8; banks::BANK_SIZE];
    raw[..8].copy_from_slice(b"CATBANK1");
    raw[8..16].copy_from_slice(&serial.to_le_bytes());
    raw[16..80].copy_from_slice(prev.as_bytes());
    raw[80..84].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    raw[84..84 + payload.len()].copy_from_slice(payload);
    let digest = protocol(&raw[..84 + payload.len()]);
    raw[84 + payload.len()..84 + payload.len() + 64].copy_from_slice(digest.as_bytes());
    let _ = slot;
    raw
}

fn groups() -> Vec<[u64; 3]> {
    let mut out = Vec::new();
    for block in 0..model::BLOCKS {
        for slot in 0..4usize {
            let first = block * 8 + model::STARTS[slot];
            let width = model::WIDTHS[slot];
            let due = (first + width - 2) * model::PERIOD_NS;
            let issue = due + 1_000_000;
            out.push([first, issue, issue + 2_000_000]);
        }
    }
    out
}

fn folds(groups: &[[u64; 3]]) -> Vec<u64> {
    let mut out = Vec::new();
    for (index, group) in groups.iter().enumerate() {
        let width = model::WIDTHS[index % 4];
        let time = group[1] + 3_000_000;
        for offset in 0..width {
            if group[0] + offset <= model::OFFERS - 2 {
                out.push(time);
            }
        }
    }
    out
}

#[test]
fn malformed_twin_banks_are_rejected() {
    let zero = "0".repeat(64);
    let payload = b"window";
    let first = bank(0, 0, &zero, payload);
    let previous = protocol(&first[..84 + payload.len()]);
    let second = bank(1, 1, &previous, payload);
    let mut raw = first.clone();
    raw.extend(&second);
    let (latest, prior) = banks::verify_pair(&raw, 1).unwrap();
    assert_eq!(latest.serial, 1);
    assert_eq!(prior.serial, 0);
    assert_eq!(latest.prev, prior.checksum);

    let mut trailing = raw.clone();
    trailing[84 + payload.len() + 64] = 255;
    trailing[banks::BANK_SIZE + 84 + payload.len() + 64] = 255;
    assert!(banks::verify_pair(&trailing, 1).is_ok());

    assert!(banks::verify_pair(&raw[..raw.len() - 1], 1).is_err());
    let mut bad = raw.clone();
    bad[0] = b'X';
    assert!(banks::verify_pair(&bad, 1).is_err());

    let pos = 84 + payload.len();
    let mut bad = raw.clone();
    bad[pos] = b'A';
    assert!(banks::verify_pair(&bad, 1).is_err());
    let mut bad = raw.clone();
    let original = bad[pos];
    bad[pos] = if original == b'0' { b'1' } else { b'0' };
    assert!(bad[pos] != original);
    assert!(banks::verify_pair(&bad, 1).is_err());

    let mut bad = raw.clone();
    bad[80..84].copy_from_slice(&(banks::BANK_SIZE as u32).to_le_bytes());
    assert!(banks::verify_pair(&bad, 1).is_err());
    let mut bad = raw.clone();
    bad[80..84].copy_from_slice(&0u32.to_le_bytes());
    assert!(banks::verify_pair(&bad, 1).is_err());
    let mut bad = raw.clone();
    bad[16..80].copy_from_slice("G".repeat(64).as_bytes());
    assert!(banks::verify_pair(&bad, 1).is_err());

    let mut swapped = second.clone();
    swapped.extend(&first);
    assert!(banks::verify_pair(&swapped, 1).is_err());

    let gap = bank(1, 3, &previous, payload);
    let mut raw_gap = first.clone();
    raw_gap.extend(gap);
    assert!(banks::verify_pair(&raw_gap, 3).is_err());

    let wrong = "1".repeat(64);
    let broken = bank(1, 1, &wrong, payload);
    let mut raw_broken = first.clone();
    raw_broken.extend(broken);
    assert!(banks::verify_pair(&raw_broken, 1).is_err());
    assert!(banks::verify_pair(&raw, 2).is_err());

    let seed = "a".repeat(64);
    let initial = banks::initial_payload(&seed);
    assert!(initial.starts_with(b"Basin01\n"));
    let initial_first = bank(0, 0, &zero, &initial);
    let initial_prev = protocol(&initial_first[..84 + initial.len()]);
    let initial_second = bank(1, 1, &initial_prev, &initial);
    assert_eq!(
        initial_first[84..84 + initial.len()],
        initial_second[84..84 + initial.len()]
    );
    assert_eq!(
        banks::expected_initial_bytes(&seed),
        4 * (84 + initial.len() as u64 + 64)
    );
}

#[test]
fn publication_folds_reject_bad_shape_horizon_and_debt() {
    let groups = groups();
    let valid = folds(&groups);
    let check = publication::check_folds(&valid, &groups).unwrap();
    assert_eq!(check.folds, model::OFFERS - 2);
    assert_eq!(check.applied_in_window, model::OFFERS - 2);
    assert!(check.met());
    assert!(check.peak_debt <= 4);

    assert!(publication::check_folds(&valid[..valid.len() - 1], &groups).is_err());
    let mut bad = valid.clone();
    bad[1] = bad[0] + 1;
    assert!(publication::check_folds(&bad, &groups).is_err());
    let mut bad = valid.clone();
    bad[4] = bad[3] - 1;
    assert!(publication::check_folds(&bad, &groups).is_err());

    let mut late = valid.clone();
    let last = late.len() - 1;
    late[last] = fairway::OFFERS * model::PERIOD_NS + 1;
    let check = publication::check_folds(&late, &groups).unwrap();
    assert_eq!(check.applied_in_window, model::OFFERS - 3);
    assert!(!check.met());

    let mut far = Vec::new();
    for (index, group) in groups.iter().enumerate() {
        let width = model::WIDTHS[index % 4];
        for offset in 0..width {
            if group[0] + offset <= model::OFFERS - 2 {
                far.push(1_000_000_000_000 + index as u64);
            }
        }
    }
    let check = publication::check_folds(&far, &groups).unwrap();
    assert!(check.peak_debt > 8);
}

fn mini_groups() -> Vec<[u64; 3]> {
    vec![[1, 100, 1000], [5, 1500, 2000]]
}

fn twin_rounds() -> Vec<[[u64; 4]; 2]> {
    vec![
        [[110, 160, 260, 300], [120, 170, 270, 310]],
        [[1510, 1560, 1660, 1700], [1520, 1570, 1670, 1710]],
    ]
}

#[test]
fn publication_rounds_require_order_release_overlap_and_extra_switch() {
    let mini = mini_groups();
    let rounds = twin_rounds();
    let stats = publication::check_rounds(&rounds, "Twin", false, &mini, 0).unwrap();
    assert_eq!(stats.rounds, 2);
    assert_eq!(stats.write_overlap_rounds, 2);
    assert_eq!(stats.write_overlap_ns, 80);
    assert_eq!(stats.write_sum_ns, 200);
    assert_eq!(stats.sync_sum_ns, 400);
    assert_eq!(stats.sync_overlap_rounds, 2);
    assert_eq!(stats.sync_overlap_ns, 180);
    assert_eq!(stats.sync_wait_union_ns, 220);
    assert_eq!(stats.check_sum_ns, 160);
    assert_eq!(stats.queue_max_ns, 10);
    assert_eq!(stats.queue_sum_ns, 20);
    assert_eq!(stats.last_checked_ns, 1710);
    assert!(stats.true_overlap());
    assert!(stats.sync_overlap());

    assert!(
        publication::check_rounds(&[], "Serial", false, &mini, 0)
            .unwrap()
            .rounds
            == 0
    );
    assert!(publication::check_rounds(&rounds, "Serial", false, &mini, 0).is_err());
    assert!(publication::check_rounds(&rounds[..1], "Twin", false, &mini, 0).is_err());

    let mut bad = rounds.clone();
    bad[0][0][1] = 100;
    assert!(publication::check_rounds(&bad, "Twin", false, &mini, 0).is_err());
    let mut bad = rounds.clone();
    bad[0][0][3] = 1001;
    assert!(publication::check_rounds(&bad, "Twin", false, &mini, 0).is_err());
    let mut bad = rounds.clone();
    bad[0][0][0] = 99;
    assert!(publication::check_rounds(&bad, "Twin", false, &mini, 0).is_err());

    let separate = vec![
        [[110, 160, 260, 300], [400, 450, 550, 600]],
        [[1510, 1560, 1660, 1700], [1800, 1850, 1950, 1990]],
    ];
    let stats = publication::check_rounds(&separate, "Twin", false, &mini, 0).unwrap();
    assert_eq!(stats.write_overlap_rounds, 0);
    assert_eq!(stats.sync_overlap_rounds, 0);
    assert_eq!(stats.sync_wait_union_ns, stats.sync_sum_ns);
    assert!(!stats.true_overlap());
    assert!(!stats.sync_overlap());

    let mut extra = rounds.clone();
    extra.push([[2010, 2060, 2160, 2200], [2020, 2070, 2170, 2210]]);
    let stats = publication::check_rounds(&extra, "Twin", true, &mini, 2210).unwrap();
    assert_eq!(stats.rounds, 3);
    let mut bad = extra.clone();
    bad[2][1][3] = 2211;
    assert!(publication::check_rounds(&bad, "Twin", true, &mini, 2210).is_err());
    let mut bad = extra.clone();
    bad[2][0][0] = 1999;
    assert!(publication::check_rounds(&bad, "Twin", true, &mini, 2210).is_err());
}

fn gate_row() -> Value {
    json!({
        "coverage":true,"low_entry":true,"foreground_met":true,
        "completion_ns":fairway::DEADLINE_NS,
        "sync_stalls":0,"stalls128":0,
        "audit":{
            "audit_met":true,"end_debt":8,"peak_lag":192,
            "max_age_ns":2_000_000_000u64
        },
        "flow":{
            "peak_unconfirmed":128u64 << 20,"overlapped_steps":1,
            "wait_ns":0,"drain_ns":0,"steps":1,"step_ns":1,
            "max_step_ns":1,"final_ns":1
        },
        "combined_met":true,"headroom_met":true,"reserve_with_audit":true,
        "max_callers":fairway::MAX_CALLERS,
        "service_ns":fairway::SERVICE_BUDGET_NS
    })
}

#[test]
fn missed_operating_gates_are_reported() {
    let row = gate_row();
    assert!(verdict::evidence(&row));
    assert!(verdict::operating_gate(&row));

    let mut bad = row.clone();
    bad["coverage"] = json!(false);
    assert!(!verdict::evidence(&bad));
    let mut bad = row.clone();
    bad["audit"]["audit_met"] = json!(false);
    assert!(!verdict::evidence(&bad));
    let mut bad = row.clone();
    bad["audit"]["end_debt"] = json!(9);
    assert!(!verdict::evidence(&bad));
    let mut bad = row.clone();
    bad["flow"]["final_ns"] = json!(null);
    assert!(!verdict::evidence(&bad));

    for (path, value) in [
        ("combined_met", json!(false)),
        ("headroom_met", json!(false)),
        ("reserve_with_audit", json!(false)),
        ("completion_ns", json!(fairway::DEADLINE_NS + 1)),
        ("max_callers", json!(fairway::MAX_CALLERS + 1)),
        ("service_ns", json!(fairway::SERVICE_BUDGET_NS + 1)),
    ] {
        let mut bad = row.clone();
        bad[path] = value;
        assert!(verdict::evidence(&bad));
        assert!(!verdict::operating_gate(&bad), "gate {path}");
    }
    let mut bad = row.clone();
    bad["flow"]["peak_unconfirmed"] = json!((128u64 << 20) + 1);
    assert!(verdict::evidence(&bad));
    assert!(!verdict::operating_gate(&bad));
    let mut bad = row.clone();
    bad["flow"]["overlapped_steps"] = json!(0);
    assert!(verdict::evidence(&bad));
    assert!(!verdict::operating_gate(&bad));
}
