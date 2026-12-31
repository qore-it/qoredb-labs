//! Independent checks for the Fairway and Basin ledgers and restored feed.
use super::super::scratch;
use super::{audit_schedule, protocol};
use serde_json::{Value, json};

const PLAN: &[u8] = include_bytes!("../../../../../docs/research/fairway-protocol.md");
const MODES: [&str; 6] = ["Alone", "Full", "Paced", "Paced", "Full", "Alone"];
pub(super) const OFFERS: u64 = 4096;
const FOLDS: u64 = OFFERS - 2;
pub(super) const SEALED_AT: u64 = 2048;
pub(super) const MIN_PROGRESS: u64 = 3 << 30;
pub(super) const DEADLINE_NS: u64 = 60_000_000_000;
pub(super) const SWITCH_DEADLINE_NS: u64 = 65_520_000_000;
pub(super) const SERVICE_BUDGET_NS: u64 = 58_982_400_000;
pub(super) const WINDOW_NS: u64 = 65_536_000_000;
pub(super) const MAX_CALLERS: u64 = 8;
pub(super) const MAX_RECORDS: u64 = 8;
const MAX_RECORD_BYTES: u64 = 256 << 10;
const SELECTION_SLACK: u64 = 4096;
pub(super) const MAX_SELECTION_BYTES: u64 = MAX_RECORDS * MAX_RECORD_BYTES + SELECTION_SLACK;
const FILE_SYNCS: u64 = 12288;
const DIR_SYNCS: u64 = 4096;

fn scheduled_change(slot: u64) -> bool {
    matches!(slot % 8, 1 | 4 | 7)
}

fn change_bytes(slot: u64) -> u64 {
    let mut sum = 0;
    for key in ["current".to_owned(), format!("lane/{}", slot % 17)] {
        sum += format!("mooring {slot} {key} {}", "abc ".repeat(64)).len() as u64;
    }
    sum
}

pub(super) fn scheduled_bytes(count: u64) -> (u64, u64) {
    let mut changes = 0;
    let mut bytes = 0;
    for slot in 1..=count {
        if scheduled_change(slot) {
            changes += 1;
            bytes += change_bytes(slot);
        }
    }
    (changes, bytes)
}

pub(super) fn combined_met(
    mode: &str,
    foreground_met: bool,
    first_bytes: u64,
    completion_ns: u64,
    switch_ns: u64,
    switch_n: u64,
    extra_switch: bool,
) -> bool {
    mode != "Alone"
        && foreground_met
        && first_bytes >= MIN_PROGRESS
        && completion_ns <= DEADLINE_NS
        && switch_ns < SWITCH_DEADLINE_NS
        && switch_n < OFFERS
        && !extra_switch
}

pub(super) fn headroom_met(combined_met: bool, max_callers: u64, service_ns: u64) -> bool {
    combined_met && max_callers <= MAX_CALLERS && service_ns <= SERVICE_BUDGET_NS
}

fn num(value: &Value, field: &str) -> u64 {
    value[field]
        .as_u64()
        .unwrap_or_else(|| panic!("missing or non-numeric {field}: {value}"))
}

#[derive(Clone, Copy)]
pub(super) struct BasinArm {
    pub variant: &'static str,
    pub publications: u64,
    pub pairs: u64,
    pub formation_us: u64,
    pub copied_forward: (u64, u64),
    pub max_records: (u64, u64),
    pub binary_selection: bool,
}

pub(super) struct LedgerArm {
    pub mode: &'static str,
    pub basin: Option<BasinArm>,
}

pub(super) struct LedgerSpec<'a> {
    pub label: &'a str,
    pub prefix: &'a str,
    pub plan: &'a [u8],
    pub schema: &'a str,
    pub audit_file: &'a str,
    pub scale_marker: &'a str,
    pub arms: &'a [LedgerArm],
    pub paired: &'a [(usize, [usize; 2])],
}

pub(super) fn audit_ledgers(spec: &LedgerSpec<'_>) {
    assert_eq!(spec.arms.len(), 6);
    let dir = scratch::directory();
    let hash = protocol(spec.plan);
    let base = scratch::load(&dir, "base.json");
    let genesis = scratch::load(&dir, "genesis.json");
    assert_eq!(base["store"]["store_id"], genesis["store_id"]);
    assert_eq!(num(&base["store"], "head"), scratch::COUNT);
    assert_eq!(num(&base["store"], "events"), scratch::COUNT * 4);
    assert_eq!(num(&base["store"], "logical_payload_bytes"), scratch::BYTES);
    let (changes, suffix) = scheduled_bytes(OFFERS);
    let head = scratch::COUNT + changes;
    let events = scratch::COUNT * 4 + changes * 2;
    assert_eq!((changes, suffix), (1536, 849_208));
    assert_eq!((head, events), (26_536, 103_072));
    assert_eq!(head - 1, 26_535);
    assert!(!dir.join("source").exists());
    let mut combined = vec![];
    let mut headroom = vec![];
    let mut samples = vec![];
    for (i, expected) in spec.arms.iter().enumerate() {
        let mode = expected.mode;
        let arm = dir.join(format!("{}-{i}", spec.prefix));
        assert!(!arm.join("source").exists());
        assert!(!arm.join("prefix").exists());
        let replacement = arm.join("replacement");
        assert!(replacement.join("manifest.json").is_file());
        assert!(replacement.join("store.qdb").is_file());
        let sealed = arm.join("sealed").join("overlay");
        assert!(sealed.is_file());
        assert!(arm.join("recovered").join("store.qdb").is_file());
        let binary = expected.basin.is_some_and(|b| b.binary_selection);
        if binary {
            assert!(!arm.join("queue").exists());
            assert!(!arm.join("witness").exists());
        }
        let run = scratch::load(&dir, &format!("{}-{i}.json", spec.prefix));
        let started = scratch::load(&dir, &format!("started-{i}.json"));
        match &expected.basin {
            Some(arm) => assert_eq!(
                started,
                json!({
                    "index":i,"variant":arm.variant,"mode":mode,"protocol":hash
                })
            ),
            None => assert_eq!(started, json!({"index":i,"mode":mode,"protocol":hash})),
        }
        assert!(!dir.join(format!("failed-{i}.json")).exists());
        let selected = if binary {
            super::basin::check_selection(&arm, &run)
        } else {
            scratch::load(&arm, "selection/latest")
        };
        assert_eq!(selected["tip"]["base"], base["sha256"]);
        assert_eq!(selected["tip"]["n"], OFFERS);
        assert_eq!(selected["seal"]["anchor"]["base"], base["sha256"]);
        assert_eq!(selected["seal"]["anchor"]["n"], SEALED_AT);
        assert_eq!(selected["seal"]["bytes"], run["seal_bytes"]);
        assert_eq!(
            replacement.join("store.qdb").metadata().unwrap().len(),
            num(&base, "physical_bytes")
        );
        assert_eq!(run["protocol"], hash);
        assert_eq!(run["base"], base["sha256"]);
        assert_eq!(run["mode"], mode);
        assert_eq!(num(&run, "index"), i as u64);
        if let Some(arm) = &expected.basin {
            assert_eq!(run["variant"], arm.variant);
            assert_eq!(num(&run, "publications"), arm.publications);
            assert_eq!(num(&run, "pairs"), arm.pairs);
            assert_eq!(num(&run, "formation_us"), arm.formation_us);
            assert!(num(&run, "uncovered_formation_ns") <= arm.formation_us * 1000);
            let copied = num(&run, "copied_forward_bytes");
            assert!((arm.copied_forward.0..=arm.copied_forward.1).contains(&copied));
            let records = num(&run, "max_records");
            assert!((arm.max_records.0..=arm.max_records.1).contains(&records));
        }
        assert_eq!(num(&run, "head"), head);
        assert_eq!(num(&run, "events"), events);
        assert_eq!(num(&run, "acked"), head - 1);
        assert_eq!(num(&run, "pending"), head);
        assert_eq!(num(&run, "logical"), scratch::BYTES + suffix);
        assert_eq!(num(&run, "copy_bytes"), num(&base, "physical_bytes"));
        assert_eq!(num(&run, "replayed"), 2);
        assert!(run["scratch"].as_u64().is_some());
        let _ = num(&run, "setup_us");
        let clock = &run["clock"];
        assert_eq!(num(clock, "offers"), OFFERS);
        let issued = num(clock, "issued");
        let replied = num(clock, "replies");
        let applied = num(clock, "applied");
        assert_eq!(issued + num(clock, "not_issued"), OFFERS);
        assert_eq!(replied + num(clock, "late"), OFFERS);
        assert_eq!(replied + num(clock, "in_flight"), issued);
        assert_eq!(applied + num(clock, "applied_late"), FOLDS);
        assert_eq!(num(clock, "folds"), FOLDS);
        let debt = num(clock, "peak_debt_bound");
        assert!(debt <= 8, "debt {debt}");
        let syncs = match &expected.basin {
            Some(arm) if arm.binary_selection => (arm.publications, arm.publications),
            _ => (FILE_SYNCS, DIR_SYNCS),
        };
        assert_eq!(num(clock, "file_syncs"), syncs.0);
        assert_eq!(num(clock, "dir_syncs"), syncs.1);
        let writer = issued == OFFERS && replied == OFFERS && applied == FOLDS;
        let foreground = run["foreground_met"].as_bool().unwrap();
        assert_eq!(foreground, writer);
        let overlap = num(clock, "during_transfer");
        if mode == "Alone" {
            assert_eq!(overlap, 0);
        } else {
            assert!(overlap > 8);
        }
        assert_eq!(
            clock["window_met"].as_bool().unwrap(),
            writer && overlap > 8
        );
        let service_us = num(clock, "service_us");
        let phases = num(clock, "ordinary_us")
            + num(clock, "capture_encode_us")
            + num(clock, "publish_us")
            + num(clock, "residual_us");
        assert!(service_us >= phases && service_us <= phases + 3);
        let publish_us = num(clock, "publish_us");
        assert!(
            num(clock, "file_sync_us") + num(clock, "dir_sync_us") + num(clock, "readback_us")
                <= publish_us
        );
        for field in [
            "span_us",
            "scheduled_p99_us",
            "issued_p99_us",
            "max_start_delay_us",
            "apply_us",
            "transfer_us",
        ] {
            let _ = num(clock, field);
        }
        let selection_us = num(&run, "selection_us");
        assert!(selection_us <= publish_us);
        let service_ns = num(&run, "service_ns");
        assert_eq!(service_ns / 1000, service_us);
        let copy_start_ns = num(&run, "copy_start_ns");
        let completion_ns = num(&run, "completion_ns");
        assert!(completion_ns >= copy_start_ns);
        assert_eq!(
            num(clock, "transfer_us"),
            (completion_ns - copy_start_ns) / 1000
        );
        if mode == "Alone" {
            assert!(copy_start_ns >= WINDOW_NS);
        }
        let bins = run["checkpoints"].as_array().unwrap();
        assert_eq!(bins.len(), 8);
        let mut last = [0, 0, 0];
        let mut first_bytes = 0;
        for (b, bin) in bins.iter().enumerate() {
            let bin = bin.as_array().unwrap();
            assert_eq!(bin.len(), 4);
            let count = OFFERS / 8 * (b as u64 + 1);
            assert_eq!(bin[0].as_u64().unwrap(), count);
            let unissued = bin[1].as_u64().unwrap();
            let unanswered = bin[2].as_u64().unwrap();
            let bytes = bin[3].as_u64().unwrap();
            assert!(unissued <= count && unanswered <= count);
            let current = [count - unissued, count - unanswered, bytes];
            assert!(current[1] <= current[0] && current[0] <= count);
            assert!(current.iter().zip(last).all(|(n, old)| *n >= old));
            last = current;
            if b == 0 {
                first_bytes = bytes;
            }
        }
        assert_eq!(last[0], issued);
        assert_eq!(last[1], replied);
        assert_eq!(last[2], num(&run, "in_window_bytes"));
        let copy_bytes = num(&run, "copy_bytes");
        assert!(last[2] <= copy_bytes);
        if completion_ns <= WINDOW_NS {
            assert_eq!(last[2], copy_bytes);
        }
        if mode == "Alone" {
            assert_eq!(last[2], 0);
        }
        let max_callers = num(&run, "max_callers");
        assert!((1..=OFFERS).contains(&max_callers));
        assert!(max_callers <= num(&run, "peak_at_offer") && num(&run, "peak_at_offer") <= OFFERS);
        assert!(bins.iter().all(|b| b[2].as_u64().unwrap() <= max_callers));
        assert!(num(&run, "blocked_offers") <= OFFERS);
        let selection_bytes = num(&run, "selection_bytes");
        let selection_bound = match &expected.basin {
            Some(arm) if arm.binary_selection => arm.publications * MAX_SELECTION_BYTES,
            _ => OFFERS * 1024,
        };
        assert!(selection_bytes > 0 && selection_bytes <= selection_bound);
        let seal_bytes = num(&run, "seal_bytes");
        assert_eq!(seal_bytes, sealed.metadata().unwrap().len());
        assert_eq!(num(&run, "sealed_at"), SEALED_AT);
        let switch_n = num(&run, "switch_n");
        assert!(switch_n > SEALED_AT && switch_n <= OFFERS);
        let switch_ns = num(&run, "switch_ns");
        assert!(switch_ns >= completion_ns && switch_ns >= num(&run, "seal_ns"));
        let extra_switch = run["extra_switch"].as_bool().unwrap();
        if mode == "Alone" {
            assert!(extra_switch);
        }
        if extra_switch {
            assert_eq!(switch_n, OFFERS);
            assert!(num(&run, "extra_switch_bytes") > 0);
        } else {
            assert_eq!(num(&run, "extra_switch_bytes"), 0);
            assert!(switch_ns >= (switch_n - 1) * 16_000_000);
            assert!(switch_ns / 1000 <= num(clock, "span_us"));
        }
        assert_eq!(num(&run, "generation"), 1);
        assert!(num(&run, "prefix_rows") > 0);
        assert!(num(&run, "suffix_rows") > 0);
        let combined_verdict = combined_met(
            mode,
            foreground,
            first_bytes,
            completion_ns,
            switch_ns,
            switch_n,
            extra_switch,
        );
        assert_eq!(run["combined_met"].as_bool().unwrap(), combined_verdict);
        let headroom_verdict = headroom_met(combined_verdict, max_callers, service_ns);
        assert_eq!(run["headroom_met"].as_bool().unwrap(), headroom_verdict);
        combined.push(combined_verdict);
        headroom.push(headroom_verdict);
        samples.push((service_ns, max_callers));
    }
    let (info, status) = audit_schedule(
        &dir,
        &dir.join(format!("{}-2/recovered", spec.prefix)),
        OFFERS,
    );
    assert_eq!(info.logical_payload_bytes, scratch::BYTES + suffix);
    assert_eq!(info.head, head);
    assert_eq!(info.events, events);
    let marker = json!({
        "schema":spec.schema,"protocol_sha256":hash,
        "synthetic":true,"hardware_timing":false,"promotion":false,
        "qualification_evidence":false,"deployment_authorized":false,
        "base_logical":scratch::BYTES,"verified_logical":info.logical_payload_bytes,
        "head":info.head,"events":info.events,"protected_arms":6,"checked_arm":2,
        "acknowledged":status.acknowledged,"pending":status.pending_through
    });
    scratch::record(&dir, spec.audit_file, &marker);
    println!("\n{} combined windows: {combined:?}", spec.label);
    println!("{} headroom windows: {headroom:?}", spec.label);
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
        let reserve_ns = WINDOW_NS as i128 - service_ns as i128;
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
    println!("{} {marker}", spec.scale_marker);
}

pub(super) fn audit() {
    let arms: [LedgerArm; 6] = std::array::from_fn(|i| LedgerArm {
        mode: MODES[i],
        basin: None,
    });
    audit_ledgers(&LedgerSpec {
        label: "Fairway",
        prefix: "fairway",
        plan: PLAN,
        schema: "qoredb-labs/fairway-scale/v1",
        audit_file: "fairway-audit.json",
        scale_marker: "QOREDB_FAIRWAY_SCALE",
        arms: &arms,
        paired: &[],
    });
}

#[test]
fn fairway_audit_arithmetic() {
    assert_eq!(scheduled_bytes(512), (192, 105_789));
    assert_eq!(scheduled_bytes(OFFERS), (1536, 849_208));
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
    assert!(pass("Full", true, MIN_PROGRESS, 0, 0, SEALED_AT + 1, false));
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
        0,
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
    assert!(headroom_met(true, 8, SERVICE_BUDGET_NS));
    assert!(!headroom_met(true, 9, SERVICE_BUDGET_NS));
    assert!(!headroom_met(true, 8, SERVICE_BUDGET_NS + 1));
    assert!(!headroom_met(false, 8, 0));
}
