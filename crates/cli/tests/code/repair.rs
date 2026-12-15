//! Offline `qoredb repair-code`: report shape, full scrub, one-pair rebuild,
//! an explicitly withheld pair and bounded resume at external boundaries.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use crate::harness::*;
use crate::report::{MEMBER_FIELDS, assert_report, member, member_sum};
use crate::shards::*;
use crate::support::*;

type Fingerprint = Vec<(String, u64, String)>;

fn slot_fingerprints(code: &Path, slots: &[usize]) -> Vec<(usize, Fingerprint)> {
    slots
        .iter()
        .map(|slot| (*slot, fingerprint(&slot_dir(code, *slot))))
        .collect()
}

fn pair_bytes(code: &Path, pair: usize) -> u64 {
    [pair * 2, pair * 2 + 1]
        .into_iter()
        .flat_map(|slot| slot_shards(code, slot))
        .map(|file| fs::metadata(&file).expect("stat shard").len())
        .sum()
}

#[test]
fn a_complete_scrub_reports_exact_shapes_and_writes_nothing() {
    let temp = workspace();
    let seeded = seed_code(&temp, 6);
    let before = fingerprint(&seeded.code);

    let report = code_cli("repair-code", &seeded.root, &seeded.code, &["--pretty"]);
    assert_report(&report);
    assert_eq!(report["after"], json!(0), "{report}");
    assert_eq!(report["group"], Value::Null, "{report}");
    assert_eq!(report["withhold"], Value::Null, "{report}");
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
    assert_eq!(
        report["scanned_ranges"],
        json!(seeded.external_ranges),
        "{report}"
    );
    assert_eq!(
        report["through"],
        json!(seeded.external_through),
        "a complete prefix is verified through the end: {report}"
    );
    assert!(report["next"].is_null(), "the prefix is complete: {report}");
    assert_eq!(report["source_read_bytes"], json!(0), "{report}");
    assert!(
        report["pair_checks"].as_u64().unwrap_or(0) > 0,
        "shards must be pair-checked: {report}"
    );
    assert_eq!(report["pair_rejections"], json!(0), "{report}");
    for field in ["missing", "damaged", "created", "repaired", "written_bytes"] {
        assert_eq!(member_sum(&report, field), 0, "{field}: {report}");
    }
    assert!(member_sum(&report, "checked") > 0, "{report}");
    assert!(member_sum(&report, "read_bytes") > 0, "{report}");
    assert_eq!(fingerprint(&seeded.code), before, "a scrub wrote shards");
}

#[test]
fn a_corrupt_shard_is_renewed_by_the_same_scrub() {
    let temp = workspace();
    let seeded = seed_code(&temp, 6);
    let victim = shard_files(&seeded.code)
        .into_iter()
        .next()
        .expect("the pool holds shards");
    let slot = victim
        .strip_prefix(&seeded.code)
        .expect("shard below the code root")
        .components()
        .next()
        .and_then(|part| part.as_os_str().to_str())
        .and_then(|name| name.strip_prefix("slot-"))
        .and_then(|index| index.parse::<usize>().ok())
        .expect("slot directory name");
    let length = fs::metadata(&victim).expect("stat shard").len();
    let garbage: Vec<u8> = (0..length)
        .map(|index| (index % 251) as u8 ^ 0xa5)
        .collect();
    fs::write(&victim, &garbage).expect("corrupt one shard");

    let report = code_cli(
        "repair-code",
        &seeded.root,
        &seeded.code,
        &["--ranges", "256"],
    );
    assert_report(&report);
    assert!(
        member(&report, slot)["damaged"].as_u64().unwrap_or(0) >= 1,
        "the corrupt shard was not detected at slot-{slot}: {report}"
    );
    assert_eq!(
        member_sum(&report, "repaired"),
        member_sum(&report, "damaged"),
        "every damaged shard is renewed once: {report}"
    );
    assert_eq!(member_sum(&report, "created"), 0, "{report}");
    assert_four_shards(&seeded.code, seeded.external_ranges);

    let healthy = code_cli(
        "repair-code",
        &seeded.root,
        &seeded.code,
        &["--ranges", "256"],
    );
    assert_eq!(member_sum(&healthy, "damaged"), 0, "{healthy}");
    assert_eq!(member_sum(&healthy, "repaired"), 0, "{healthy}");
}

#[test]
fn one_pair_is_rebuilt_without_touching_the_others() {
    let temp = workspace();
    let seeded = seed_code(&temp, 6);
    let pair = 1;
    let others: Vec<usize> = (0..SLOTS).filter(|slot| slot / 2 != pair).collect();
    let untouched = slot_fingerprints(&seeded.code, &others);
    delete_pair_shards(&seeded.code, pair);

    let report = code_cli(
        "repair-code",
        &seeded.root,
        &seeded.code,
        &["--group", "1", "--ranges", "256"],
    );
    assert_report(&report);
    assert_eq!(report["group"], json!(pair), "{report}");
    assert_eq!(report["withhold"], Value::Null, "{report}");
    assert_eq!(report["source_read_bytes"], json!(0), "{report}");
    assert_eq!(
        report["scanned_ranges"],
        json!(seeded.external_ranges),
        "{report}"
    );
    assert_eq!(
        member_sum(&report, "created"),
        seeded.external_ranges,
        "one shard of every range is recreated: {report}"
    );
    assert_eq!(
        member_sum(&report, "missing"),
        seeded.external_ranges,
        "{report}"
    );
    assert_eq!(member_sum(&report, "repaired"), 0, "{report}");
    assert!(member_sum(&report, "written_bytes") > 0, "{report}");
    assert!(
        member_sum(&report, "read_bytes") > 0,
        "surviving shards were not read: {report}"
    );
    assert_eq!(
        report["shard_bytes"],
        json!(pair_bytes(&seeded.code, pair)),
        "shard_bytes is the sum of ceil(length/2): {report}"
    );
    for slot in &others {
        for field in MEMBER_FIELDS {
            if *field == "checked" || *field == "read_bytes" {
                continue;
            }
            assert_eq!(
                member(&report, *slot)[field],
                json!(0),
                "a donor slot-{slot} was written: {report}"
            );
        }
    }
    assert_eq!(
        slot_fingerprints(&seeded.code, &others),
        untouched,
        "the other pairs changed"
    );
    assert_eq!(
        slot_shards(&seeded.code, pair * 2).len() + slot_shards(&seeded.code, pair * 2 + 1).len(),
        seeded.external_ranges as usize
    );
    assert_four_shards(&seeded.code, seeded.external_ranges);

    let healthy = code_cli(
        "repair-code",
        &seeded.root,
        &seeded.code,
        &["--group", "1", "--ranges", "256"],
    );
    assert_eq!(member_sum(&healthy, "created"), 0, "{healthy}");
    assert_eq!(member_sum(&healthy, "repaired"), 0, "{healthy}");
    assert_eq!(member_sum(&healthy, "written_bytes"), 0, "{healthy}");
}

#[test]
fn a_withheld_pair_is_never_required_or_rewritten() {
    let temp = workspace();
    let seeded = seed_code(&temp, 6);
    let group = 1;
    let withheld = 3;
    let hidden: Vec<(usize, std::path::PathBuf)> = [withheld * 2, withheld * 2 + 1]
        .into_iter()
        .map(|slot| (slot, remove_slot_dir(&seeded.code, slot)))
        .collect();
    delete_pair_shards(&seeded.code, group);
    let others: Vec<usize> = (0..SLOTS)
        .filter(|slot| slot / 2 != withheld && slot / 2 != group)
        .collect();
    let untouched = slot_fingerprints(&seeded.code, &others);

    let refused = code_run(
        "repair-code",
        &seeded.root,
        &seeded.code,
        &["--group", "1", "--ranges", "256"],
    );
    assert!(
        !refused.status.success(),
        "repair without the withheld pair must be refused: {}",
        String::from_utf8_lossy(&refused.stdout)
    );

    let report = code_cli(
        "repair-code",
        &seeded.root,
        &seeded.code,
        &["--group", "1", "--withhold", "3", "--ranges", "256"],
    );
    assert_report(&report);
    assert_eq!(report["group"], json!(group), "{report}");
    assert_eq!(report["withhold"], json!(withheld), "{report}");
    assert_eq!(
        member_sum(&report, "created"),
        seeded.external_ranges,
        "{report}"
    );
    for slot in [withheld * 2, withheld * 2 + 1] {
        for field in MEMBER_FIELDS {
            assert_eq!(
                member(&report, slot)[field],
                json!(0),
                "the withheld slot-{slot} was touched: {report}"
            );
        }
        assert!(
            !slot_dir(&seeded.code, slot).exists(),
            "slot-{slot} reappeared"
        );
    }
    assert_eq!(
        slot_fingerprints(&seeded.code, &others),
        untouched,
        "an unconcerned pair changed"
    );
    assert_eq!(
        slot_shards(&seeded.code, group * 2).len() + slot_shards(&seeded.code, group * 2 + 1).len(),
        seeded.external_ranges as usize,
        "the rebuilt pair is whole again"
    );

    for (slot, path) in hidden {
        restore_slot_dir(&seeded.code, &path, slot);
    }
    let whole = code_cli(
        "repair-code",
        &seeded.root,
        &seeded.code,
        &["--ranges", "256"],
    );
    assert_eq!(member_sum(&whole, "missing"), 0, "{whole}");
    assert_four_shards(&seeded.code, seeded.external_ranges);
}

#[test]
fn one_range_passes_resume_only_at_external_boundaries() {
    let temp = workspace();
    let seeded = seed_code(&temp, 6);
    let mut after = 0u64;
    let mut passes = 0;
    let last = loop {
        assert!(passes < 16, "bounded pass loop did not finish");
        let after_text = after.to_string();
        let report = code_cli(
            "repair-code",
            &seeded.root,
            &seeded.code,
            &["--ranges", "1", "--after", after_text.as_str()],
        );
        assert_report(&report);
        assert_eq!(report["after"], json!(after), "{report}");
        assert_eq!(report["scanned_ranges"], json!(1), "{report}");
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

    let refused = code_run("repair-code", &seeded.root, &seeded.code, &["--after", "1"]);
    assert!(
        !refused.status.success(),
        "--after must be an external boundary: {}",
        String::from_utf8_lossy(&refused.stdout)
    );
}
