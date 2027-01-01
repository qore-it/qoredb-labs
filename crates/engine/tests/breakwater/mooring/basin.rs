//! Independent checks for the six Basin ledgers and restored feed.
use super::fairway::{
    self, BasinArm, DEADLINE_NS, LedgerArm, LedgerSpec, MAX_CALLERS, MAX_RECORDS,
    MAX_SELECTION_BYTES, MIN_PROGRESS, OFFERS, SEALED_AT, SERVICE_BUDGET_NS, SWITCH_DEADLINE_NS,
    combined_met, headroom_met,
};
use super::{protocol, scratch};
use serde_json::Value;
use std::{fs, path::Path};

const PLAN: &[u8] = include_bytes!("../../../../../docs/research/basin-protocol.md");
const VARIANTS: [&str; 6] = ["Fairway", "Single", "Pair", "Pair", "Single", "Fairway"];
const PERIOD_US: u64 = 16_000;
const SINGLE_GROUPS: [u64; 8] = [1; 8];
const PAIR_GROUPS: [u64; 5] = [2, 2, 1, 2, 1];

fn groups_in_block(variant: &str) -> &'static [u64] {
    match variant {
        "Pair" => &PAIR_GROUPS,
        "Fairway" | "Single" => &SINGLE_GROUPS,
        _ => panic!("unknown Basin variant {variant}"),
    }
}

fn publication_plan(variant: &str) -> (u64, u64, u64) {
    let groups = groups_in_block(variant);
    let blocks = OFFERS / 8;
    let publications = groups.len() as u64 * blocks;
    let pairs = groups.iter().filter(|&&size| size == 2).count() as u64 * blocks;
    (publications, pairs, pairs * PERIOD_US)
}

pub(super) fn basin_arm(variant: &'static str) -> BasinArm {
    let (publications, pairs, formation_us) = publication_plan(variant);
    let control = variant == "Fairway";
    BasinArm {
        variant,
        publications,
        pairs,
        formation_us,
        copied_forward: if control {
            (0, 0)
        } else {
            (1, (publications + 1) * MAX_SELECTION_BYTES)
        },
        max_records: if control { (0, 0) } else { (2, MAX_RECORDS) },
        binary_selection: !control,
    }
}

fn next_field<'a>(input: &mut &'a [u8], cap: usize) -> &'a [u8] {
    let (size, value) = input.split_at(4);
    let len = u32::from_le_bytes(size.try_into().unwrap()) as usize;
    assert!((1..=cap).contains(&len));
    let (bytes, rest) = value.split_at(len);
    *input = rest;
    bytes
}

pub(super) fn check_selection(dir: &Path, run: &Value) -> Value {
    let path = dir.join("selection/latest");
    let metadata = fs::symlink_metadata(&path).unwrap();
    assert!(metadata.file_type().is_file());
    assert!((73..=MAX_SELECTION_BYTES).contains(&metadata.len()));
    let raw = fs::read(path).unwrap();
    let (data, checksum) = raw.split_at(raw.len() - 64);
    assert_eq!(protocol(data).as_bytes(), checksum);
    let mut input = data.strip_prefix(b"Basin01\n").unwrap();
    let head: Value = serde_json::from_slice(next_field(&mut input, 1024)).unwrap();
    assert_eq!(head, scratch::load(dir, "checked.json"));
    assert_eq!(head.as_object().unwrap().len(), 2);
    let mut records = vec![];
    while !input.is_empty() {
        assert!(records.len() < MAX_RECORDS as usize);
        records.push(next_field(&mut input, 262144));
    }
    let num = |key: &str| run[key].as_u64().unwrap();
    assert!((2..=num("max_records")).contains(&(records.len() as u64)));
    let mut expected = head["tip"].clone();
    for body in records.into_iter().rev() {
        assert_eq!(expected["hash"], protocol(body));
        let row: Value = serde_json::from_slice(body).unwrap();
        assert!(!row["rows"].as_array().unwrap().is_empty());
        assert_eq!(row["prior"]["base"], expected["base"]);
        assert_eq!(row["prior"]["n"].as_u64().unwrap() + 1, expected["n"]);
        expected = row["prior"].clone();
    }
    let total = num("selection_bytes") + num("extra_switch_bytes");
    assert_eq!(
        num("prior_read_bytes") + metadata.len(),
        num("initial_bytes") + total
    );
    assert!(total > num("change_bytes") + num("copied_forward_bytes"));
    assert_eq!(num("witness_bytes"), 0);
    let seal = dir.join("sealed/overlay");
    assert!(seal.metadata().unwrap().len() <= 256 << 20);
    assert_eq!(head["seal"]["hash"], protocol(&fs::read(seal).unwrap()));
    head
}

fn arms() -> [LedgerArm; 6] {
    std::array::from_fn(|i| LedgerArm {
        mode: "Paced",
        basin: Some(basin_arm(VARIANTS[i])),
        busy: None,
    })
}

pub(super) fn audit() {
    let arms = arms();
    let paired = [(2, [0, 1]), (3, [4, 5])];
    fairway::audit_ledgers(&LedgerSpec {
        label: "Basin",
        prefix: "basin",
        plan: PLAN,
        schema: "qoredb-labs/basin-scale/v1",
        audit_file: "basin-audit.json",
        scale_marker: "QOREDB_BASIN_SCALE",
        arms: &arms,
        paired: &paired,
    });
}

pub(super) fn compare(
    spec: &LedgerSpec<'_>,
    samples: &[(u64, u64)],
    headroom: &[bool],
    combined: &[bool],
) {
    let comparison = if spec.paired.is_empty() {
        "paced"
    } else {
        "paired"
    };
    println!(
        "Both {comparison} windows met: {}",
        combined[2] && combined[3]
    );
    println!(
        "Both {comparison} headroom met: {}",
        headroom[2] && headroom[3]
    );
    for &(arm, controls) in spec.paired {
        let (service_ns, max_callers) = samples[arm];
        let variant = spec.arms[arm].basin.as_ref().unwrap().variant;
        let reserve_ns = fairway::WINDOW_NS as i128 - service_ns as i128;
        let budget_remaining_ns = SERVICE_BUDGET_NS as i128 - service_ns as i128;
        println!(
            "Paired arm {arm} ({variant}): service_ns={service_ns} max_callers={max_callers} reserve_ns={reserve_ns} budget_remaining_ns={budget_remaining_ns} headroom_met={}",
            headroom[arm]
        );
        for &control in &controls {
            let (control_service_ns, control_callers) = samples[control];
            let control_variant = spec.arms[control].basin.as_ref().unwrap().variant;
            let delta_ns = service_ns as i128 - control_service_ns as i128;
            println!(
                "Paired arm {arm} vs control arm {control} ({control_variant}): paired_service_ns={service_ns} control_service_ns={control_service_ns} delta_ns={delta_ns} control_max_callers={control_callers} control_headroom_met={}",
                headroom[control]
            );
        }
    }
}

#[test]
fn basin_audit_arithmetic() {
    assert_eq!(publication_plan("Fairway"), (OFFERS, 0, 0));
    assert_eq!(publication_plan("Single"), (OFFERS, 0, 0));
    assert_eq!(publication_plan("Pair"), (2560, 1536, 24_576_000));
    for variant in ["Fairway", "Single", "Pair"] {
        let (publications, pairs, formation_us) = publication_plan(variant);
        assert_eq!(publications + pairs, OFFERS);
        assert_eq!(formation_us, pairs * PERIOD_US);
        assert_eq!(basin_arm(variant).publications, publications);
        assert_eq!(basin_arm(variant).pairs, pairs);
        assert_eq!(basin_arm(variant).formation_us, formation_us);
    }
    let pair = groups_in_block("Pair");
    assert_eq!(pair, &[2, 2, 1, 2, 1]);
    assert_eq!(pair.iter().sum::<u64>(), 8);
    assert_eq!(pair.iter().filter(|&&size| size == 2).count(), 3);
    assert_eq!(pair.iter().filter(|&&size| size == 1).count(), 2);
    assert_eq!(groups_in_block("Single"), &[1; 8]);
    assert_eq!(groups_in_block("Single").iter().sum::<u64>(), 8);
    assert_eq!(MAX_RECORDS, 8);
    assert_eq!(MAX_SELECTION_BYTES, 8 * 262_144 + 4096);
    let pair_arm = basin_arm("Pair");
    assert_eq!(pair_arm.publications * MAX_SELECTION_BYTES, 5_379_194_880);
    let single = basin_arm("Single");
    assert!(single.binary_selection);
    assert_eq!(
        single.copied_forward,
        (1, (OFFERS + 1) * MAX_SELECTION_BYTES)
    );
    assert_eq!(single.max_records, (2, MAX_RECORDS));
    let control = basin_arm("Fairway");
    assert!(!control.binary_selection);
    assert_eq!(control.copied_forward, (0, 0));
    assert_eq!(control.max_records, (0, 0));
    for (i, arm) in arms().iter().enumerate() {
        assert_eq!(arm.mode, "Paced");
        assert_eq!(arm.basin.unwrap().variant, VARIANTS[i]);
    }
    let pass = combined_met;
    assert!(pass(
        "Paced",
        true,
        MIN_PROGRESS,
        DEADLINE_NS,
        SWITCH_DEADLINE_NS - 1,
        OFFERS - 1,
        false
    ));
    assert!(!pass(
        "Alone",
        true,
        MIN_PROGRESS,
        DEADLINE_NS,
        0,
        SEALED_AT + 1,
        false
    ));
    assert!(!pass(
        "Paced",
        false,
        MIN_PROGRESS,
        DEADLINE_NS,
        0,
        SEALED_AT + 1,
        false
    ));
    assert!(!pass(
        "Paced",
        true,
        MIN_PROGRESS - 1,
        DEADLINE_NS,
        0,
        SEALED_AT + 1,
        false
    ));
    assert!(!pass(
        "Paced",
        true,
        MIN_PROGRESS,
        DEADLINE_NS + 1,
        0,
        SEALED_AT + 1,
        false
    ));
    assert!(!pass(
        "Paced",
        true,
        MIN_PROGRESS,
        DEADLINE_NS,
        SWITCH_DEADLINE_NS,
        SEALED_AT + 1,
        false
    ));
    assert!(!pass(
        "Paced",
        true,
        MIN_PROGRESS,
        DEADLINE_NS,
        SWITCH_DEADLINE_NS - 1,
        OFFERS,
        false
    ));
    assert!(!pass(
        "Paced",
        true,
        MIN_PROGRESS,
        DEADLINE_NS,
        SWITCH_DEADLINE_NS - 1,
        OFFERS - 1,
        true
    ));
    assert!(headroom_met(true, MAX_CALLERS, SERVICE_BUDGET_NS));
    assert!(!headroom_met(true, MAX_CALLERS + 1, SERVICE_BUDGET_NS));
    assert!(!headroom_met(true, MAX_CALLERS, SERVICE_BUDGET_NS + 1));
    assert!(!headroom_met(false, MAX_CALLERS, 0));
}
