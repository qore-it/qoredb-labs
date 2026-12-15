//! Offline `qoredb repair-pool`: report shape, bounded passes, one-slot
//! selective repair, the eight-directory requirement and read-only seeding from
//! an existing legacy primary.

use std::fs;

use serde_json::{Value, json};

use crate::harness::*;
use crate::support::*;
use crate::tier_seed::{SeededTier, seed_tier};

const MEMBER_FIELDS: &[&str] = &[
    "checked",
    "missing",
    "damaged",
    "created",
    "repaired",
    "read_bytes",
    "written_bytes",
    "readback_bytes",
];

const REPORT_FIELDS: &[&str] = &[
    "store_id",
    "head",
    "external_through",
    "external_ranges",
    "external_bytes",
    "after",
    "through",
    "next",
    "member",
    "scanned_ranges",
    "selected_ranges",
    "selected_bytes",
    "source_read_bytes",
    "members",
];

fn member(report: &Value, index: usize) -> &Value {
    &report["members"]
        .as_array()
        .unwrap_or_else(|| panic!("report has no member array: {report}"))[index]
}

fn member_sum(report: &Value, field: &str) -> u64 {
    (0..SLOTS)
        .map(|index| member(report, index)[field].as_u64().unwrap_or(0))
        .sum()
}

pub(crate) fn assert_report(report: &Value) {
    for field in REPORT_FIELDS {
        assert!(
            report.get(*field).is_some(),
            "repair report misses {field}: {report}"
        );
    }
    assert!(report["store_id"].is_array(), "{report}");
    assert!(report["head"].as_u64().is_some(), "{report}");
    assert!(report["external_through"].as_u64().is_some(), "{report}");
    assert!(report["external_ranges"].as_u64().is_some(), "{report}");
    assert!(report["external_bytes"].as_u64().is_some(), "{report}");
    assert!(report["after"].as_u64().is_some(), "{report}");
    assert!(report["through"].as_u64().is_some(), "{report}");
    assert!(
        report["next"].is_null() || report["next"].as_u64().is_some(),
        "{report}"
    );
    assert!(
        report["member"].is_null()
            || report["member"]
                .as_u64()
                .is_some_and(|slot| slot < SLOTS as u64),
        "{report}"
    );
    for field in [
        "scanned_ranges",
        "selected_ranges",
        "selected_bytes",
        "source_read_bytes",
    ] {
        assert!(
            report[field].as_u64().is_some(),
            "{field} is not a count: {report}"
        );
    }
    let members = report["members"]
        .as_array()
        .unwrap_or_else(|| panic!("members is not an array: {report}"));
    assert_eq!(members.len(), SLOTS, "one entry per slot: {report}");
    for (index, entry) in members.iter().enumerate() {
        for field in MEMBER_FIELDS {
            assert!(
                entry[field].as_u64().is_some(),
                "member {index} misses {field}: {report}"
            );
        }
    }
}

fn assert_all_members_zero(report: &Value) {
    for index in 0..SLOTS {
        for field in MEMBER_FIELDS {
            assert_eq!(
                member(report, index)[field],
                json!(0),
                "member {index} {field} was not zero: {report}"
            );
        }
    }
}

#[test]
fn a_complete_pass_reports_exact_shapes_and_needs_no_donor() {
    let temp = workspace();
    let seeded = seed_pool(&temp, 6);
    let report = pool_cli("repair-pool", &seeded.root, &seeded.pool, &["--pretty"]);
    assert_report(&report);
    assert_eq!(report["after"], json!(0), "{report}");
    assert_eq!(report["member"], Value::Null, "{report}");
    assert_eq!(
        report["external_through"],
        json!(seeded.external_through),
        "{report}"
    );
    assert_eq!(
        report["external_ranges"],
        json!(seeded.external_ranges),
        "{report}"
    );
    assert_eq!(
        report["external_bytes"],
        json!(seeded.external_bytes),
        "{report}"
    );
    let selected = report["selected_ranges"].as_u64().expect("selected");
    assert!(
        selected >= 1 && selected <= seeded.external_ranges,
        "{report}"
    );
    assert_eq!(
        report["through"],
        json!(seeded.external_through),
        "a complete prefix is verified through the end: {report}"
    );
    assert!(report["next"].is_null(), "the prefix is complete: {report}");
    assert!(
        report["scanned_ranges"].as_u64().unwrap_or(0) >= 1,
        "{report}"
    );
    assert_eq!(report["source_read_bytes"], json!(0), "{report}");
    assert_eq!(member_sum(&report, "missing"), 0, "{report}");
    assert_eq!(member_sum(&report, "damaged"), 0, "{report}");
    assert_eq!(member_sum(&report, "created"), 0, "{report}");
    assert_eq!(member_sum(&report, "repaired"), 0, "{report}");
    assert!(member_sum(&report, "checked") > 0, "{report}");
    assert!(member_sum(&report, "read_bytes") > 0, "{report}");
    assert_eq!(member_sum(&report, "written_bytes"), 0, "{report}");
}

#[test]
fn one_range_passes_resume_only_at_external_boundaries() {
    let temp = workspace();
    let seeded = seed_pool(&temp, 6);
    let mut after = 0u64;
    let mut passes = 0;
    let last = loop {
        assert!(passes < 16, "bounded pass loop did not finish");
        let after_text = after.to_string();
        let report = pool_cli(
            "repair-pool",
            &seeded.root,
            &seeded.pool,
            &["--ranges", "1", "--after", after_text.as_str()],
        );
        assert_report(&report);
        assert_eq!(report["after"], json!(after), "{report}");
        assert_eq!(report["selected_ranges"], json!(1), "{report}");
        assert_eq!(report["member"], Value::Null, "{report}");
        let step = report["through"].as_u64().expect("through");
        assert!(step > after, "the pass made no progress: {report}");
        passes += 1;
        match report["next"].as_u64() {
            Some(next) => {
                assert_eq!(next, step, "next is the following boundary: {report}");
                after = next;
            }
            None => break step,
        }
    };
    assert!(passes >= 2, "the fixture needs several ranges: {passes}");
    assert_eq!(last, seeded.external_through, "the walks converged");

    let refused = pool_run("repair-pool", &seeded.root, &seeded.pool, &["--after", "1"]);
    assert!(
        !refused.status.success(),
        "--after must be an external boundary: {}",
        String::from_utf8_lossy(&refused.stdout)
    );
}

#[test]
fn selective_repair_touches_one_slot_and_reads_a_donor_only_when_needed() {
    let temp = workspace();
    let seeded = seed_pool(&temp, 6);
    let target = nonempty_slots(&seeded.pool)[0];
    let copies = slot_files(&seeded.pool, target);
    assert!(!copies.is_empty());
    for copy in &copies {
        fs::remove_file(copy).expect("remove target copy");
    }

    let slot = target.to_string();
    let report = pool_cli(
        "repair-pool",
        &seeded.root,
        &seeded.pool,
        &["--member", slot.as_str(), "--ranges", "256"],
    );
    assert_report(&report);
    assert_eq!(report["member"], json!(target), "{report}");
    assert!(
        member(&report, target)["checked"].as_u64().unwrap_or(0) > 0,
        "the target slot was not checked: {report}"
    );
    assert_eq!(
        member(&report, target)["created"],
        json!(copies.len()),
        "only the removed target copies were recreated: {report}"
    );
    let donors: Vec<usize> = (0..SLOTS).filter(|index| *index != target).collect();
    let donor_checked: u64 = donors
        .iter()
        .map(|index| member(&report, *index)["checked"].as_u64().unwrap_or(0))
        .sum();
    let donor_reads: u64 = donors
        .iter()
        .map(|index| member(&report, *index)["read_bytes"].as_u64().unwrap_or(0))
        .sum();
    let donor_writes: u64 = donors
        .iter()
        .map(|index| {
            member(&report, *index)["written_bytes"]
                .as_u64()
                .unwrap_or(0)
                + member(&report, *index)["created"].as_u64().unwrap_or(0)
                + member(&report, *index)["repaired"].as_u64().unwrap_or(0)
        })
        .sum();
    assert!(
        donor_checked >= 1,
        "a missing copy needs one verified donor: {report}"
    );
    assert!(
        donor_reads > 0,
        "the donor bytes were not charged: {report}"
    );
    assert_eq!(
        donor_writes, 0,
        "selective repair must not write a donor: {report}"
    );
    for index in donors {
        assert_eq!(
            member(&report, index)["readback_bytes"],
            json!(0),
            "selective repair wrote a donor at member {index}: {report}"
        );
    }
    assert_eq!(slot_files(&seeded.pool, target).len(), copies.len());
    assert_three_copies(&seeded.pool, seeded.external_ranges);

    let healthy = pool_cli(
        "repair-pool",
        &seeded.root,
        &seeded.pool,
        &["--member", slot.as_str(), "--ranges", "256"],
    );
    assert_eq!(healthy["member"], json!(target), "{healthy}");
    assert_eq!(member(&healthy, target)["created"], json!(0), "{healthy}");
    assert_eq!(member(&healthy, target)["repaired"], json!(0), "{healthy}");
    assert!(
        member(&healthy, target)["read_bytes"].as_u64().unwrap_or(0) > 0,
        "the target is read first: {healthy}"
    );
    for index in 0..SLOTS {
        if index == target {
            continue;
        }
        for field in MEMBER_FIELDS {
            assert_eq!(
                member(&healthy, index)[field],
                json!(0),
                "a healthy selective pass read a donor at member {index}: {healthy}"
            );
        }
    }
    assert_eq!(healthy["source_read_bytes"], json!(0), "{healthy}");
}

fn seed_legacy(temp: &tempfile::TempDir) -> SeededTier {
    let legacy = seed_tier(temp, 4);
    assert!(legacy.external_ranges >= 2, "fixture needs ranges");
    legacy
}

#[test]
fn source_dir_seeds_an_empty_pool_without_mutating_it() {
    let temp = workspace();
    let legacy = seed_legacy(&temp);
    let before = fingerprint(&legacy.tier);
    assert!(!before.is_empty(), "legacy primary must hold objects");

    let pool = slot_pool(&temp, "seed-pool");
    let report = pool_cli(
        "repair-pool",
        &legacy.root,
        &pool,
        &["--source-dir", path_of(&legacy.tier), "--ranges", "256"],
    );
    assert_report(&report);
    assert_eq!(report["member"], Value::Null, "{report}");
    assert!(report["next"].is_null(), "the prefix is complete: {report}");
    let selected = report["selected_ranges"].as_u64().expect("selected");
    assert!(selected >= 1, "{report}");
    assert!(
        report["source_read_bytes"].as_u64().unwrap_or(0) > 0,
        "seeding must read the verified source: {report}"
    );
    assert_eq!(
        member_sum(&report, "created"),
        3 * selected,
        "each seeded range gets three copies: {report}"
    );
    assert_three_copies(&pool, legacy.external_ranges);
    assert_eq!(
        fingerprint(&legacy.tier),
        before,
        "repair mutated the read-only legacy source"
    );

    let document = pool_cli("point", &legacy.root, &pool, &["seed-doc-1"]);
    assert_eq!(
        document["operation"]["payload"],
        json!("seeded document 1"),
        "{document}"
    );
    let status = pool_cli("status", &legacy.root, &pool, &["--tier"]);
    assert_eq!(status["available_mask"], json!(255), "{status}");
    assert_eq!(
        status["external_through"],
        json!(legacy.external_through),
        "{status}"
    );

    let socket = temp.path().join("seeded.sock");
    let mut server =
        Server::start(&ServeSpec::new(&legacy.root, &socket).tier_pool(&pool, Some(5), false));
    let mut client = crate::wire::Client::connect(&socket).expect("connect seeded pool");
    assert!(crate::wire::graceful_shutdown(&mut client));
    assert!(
        server
            .wait_exit(std::time::Duration::from_secs(10))
            .success()
    );
}

fn repair_refuses_until_all_eight_slot_directories_exist() {
    let temp = workspace();
    let seeded = seed_pool(&temp, 4);
    let hidden = remove_slot_dir(&seeded.pool, 7);
    let refused = pool_run(
        "repair-pool",
        &seeded.root,
        &seeded.pool,
        &["--ranges", "256"],
    );
    assert!(
        !refused.status.success(),
        "repair without slot-7 must be refused: {}",
        String::from_utf8_lossy(&refused.stdout)
    );
    restore_slot_dir(&seeded.pool, &hidden, 7);
    let report = pool_cli(
        "repair-pool",
        &seeded.root,
        &seeded.pool,
        &["--ranges", "256"],
    );
    assert_report(&report);
    assert_eq!(member_sum(&report, "missing"), 0, "{report}");
}
