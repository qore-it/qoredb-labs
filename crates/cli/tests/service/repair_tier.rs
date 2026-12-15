//! Offline `qoredb repair-tier`: strict flags, bounded passes and two-way
//! renewal of missing or damaged external copies.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use crate::harness::*;
use crate::tier_seed::*;

const REPORT_FIELDS: &[&str] = &[
    "store_id",
    "head",
    "external_through",
    "external_ranges",
    "external_bytes",
    "after",
    "through",
    "next",
    "checked_ranges",
    "primary_read_bytes",
    "mirror_read_bytes",
    "written_bytes",
    "created",
    "repaired_primary",
    "repaired_mirror",
];

fn repair(seed: &SeededTier, mirror: &Path, extra: &[&str]) -> Value {
    let mut args = vec![
        "repair-tier",
        seed.root.to_str().unwrap(),
        "--tier-dir",
        seed.tier.to_str().unwrap(),
        "--mirror-dir",
        mirror.to_str().unwrap(),
    ];
    args.extend_from_slice(extra);
    let out = run_cli(&args);
    assert_success(&out, "repair-tier");
    stdout_json(&out)
}

fn assert_report(seed: &SeededTier, report: &Value) {
    for field in REPORT_FIELDS {
        assert!(
            report.get(*field).is_some(),
            "repair report misses {field}: {report}"
        );
    }
    assert_eq!(report["store_id"], seed.info["store_id"]);
    assert_eq!(report["head"], json!(seed.head));
    assert_eq!(report["external_through"], json!(seed.external_through));
    assert_eq!(report["external_ranges"], json!(seed.external_ranges));
    assert_eq!(report["external_bytes"], json!(seed.external_bytes));
}

/// Flip one byte: the length and locator stay valid, the digest does not.
fn damage(path: &Path) -> Vec<u8> {
    let original =
        fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    assert!(!original.is_empty(), "damaged object must not be empty");
    let mut damaged = original.clone();
    let middle = damaged.len() / 2;
    damaged[middle] ^= 0xff;
    fs::write(path, &damaged).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
    original
}

#[test]
fn repair_tier_flags_are_strict() {
    let temp = workspace();
    let root = temp.path().join("root");
    fs::create_dir(&root).unwrap();
    let root = root.to_str().unwrap();
    let tier = temp.path().join("tier");
    fs::create_dir(&tier).unwrap();
    let tier = tier.to_str().unwrap();
    let mirror = temp.path().join("mirror");
    fs::create_dir(&mirror).unwrap();
    let mirror = mirror.to_str().unwrap();
    let file = temp.path().join("mirror-file");
    fs::write(&file, b"not a directory").unwrap();
    let file = file.to_str().unwrap();

    let cases: &[&[&str]] = &[
        &["--tier-dir", tier, "--mirror-dir", mirror],
        &[root, "--mirror-dir", mirror],
        &[root, "--tier-dir", tier],
        &[root, "--tier-dir=", "--mirror-dir", mirror],
        &[root, "--tier-dir", tier, "--mirror-dir="],
        &[
            root,
            "--tier-dir",
            tier,
            "--mirror-dir",
            mirror,
            "--ranges",
            "0",
        ],
        &[
            root,
            "--tier-dir",
            tier,
            "--mirror-dir",
            mirror,
            "--ranges",
            "257",
        ],
        &[
            root,
            "--tier-dir",
            tier,
            "--mirror-dir",
            mirror,
            "--ranges",
            "many",
        ],
        &[
            root,
            "--tier-dir",
            tier,
            "--mirror-dir",
            mirror,
            "--after",
            "later",
        ],
        &[
            root,
            "--tier-dir",
            tier,
            "--mirror-dir",
            mirror,
            "--tier-ms",
            "5",
        ],
        &[
            root,
            "--tier-dir",
            tier,
            "--mirror-dir",
            mirror,
            "--tier-paused",
        ],
        &[root, "--tier-dir", tier, "--mirror-dir", mirror, "extra"],
        &[
            root,
            "--tier-dir",
            tier,
            "--tier-dir",
            tier,
            "--mirror-dir",
            mirror,
        ],
        &[root, "--tier-dir", tier, "--mirror-dir", tier],
        &[root, "--tier-dir", tier, "--mirror-dir", root],
        &[root, "--tier-dir", tier, "--mirror-dir", file],
    ];
    for args in cases {
        let mut argv = vec!["repair-tier"];
        argv.extend_from_slice(args);
        let out = run_cli(&argv);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
    }
    assert!(range_objects(Path::new(mirror)).is_empty());

    let help = String::from_utf8(run_cli(&["help", "repair-tier"]).stdout).unwrap();
    for needle in [
        "--tier-dir",
        "--mirror-dir",
        "--after",
        "--ranges",
        "1..=256",
        "range endpoint",
        "qoredb repair-tier ROOT",
        "not independent failure domains",
    ] {
        assert!(help.contains(needle), "repair-tier help misses {needle}");
    }
    let top = String::from_utf8(run_cli(&["help"]).stdout).unwrap();
    assert!(top.contains("repair-tier"), "{top}");
}

#[test]
fn missing_mirror_objects_are_created_from_the_tier() {
    let temp = workspace();
    let seed = seed_tier(&temp, 8);
    let mirror = temp.path().join("mirror");
    fs::create_dir(&mirror).unwrap();

    let report = repair(&seed, &mirror, &["--pretty"]);
    assert_report(&seed, &report);
    assert_eq!(report["after"], json!(0));
    assert_eq!(report["through"], json!(seed.external_through), "{report}");
    assert!(report["next"].is_null(), "{report}");
    assert_eq!(report["created"], json!(seed.external_ranges), "{report}");
    assert_eq!(report["repaired_primary"], json!(0), "{report}");
    assert_eq!(report["repaired_mirror"], json!(0), "{report}");
    assert_eq!(report["checked_ranges"], seed.external_ranges);
    for counter in ["primary_read_bytes", "mirror_read_bytes", "written_bytes"] {
        assert_eq!(report[counter], seed.external_bytes, "{report}");
    }
    assert_eq!(range_objects(&mirror).len(), seed.external_ranges as usize);
    assert_eq!(range_bytes(&mirror), seed.external_bytes);

    let again = repair(&seed, &mirror, &[]);
    assert_report(&seed, &again);
    assert_eq!(again["created"], json!(0), "{again}");
    assert_eq!(again["repaired_primary"], json!(0), "{again}");
    assert_eq!(again["repaired_mirror"], json!(0), "{again}");
    assert_eq!(again["written_bytes"], json!(0), "{again}");
    assert_eq!(again["through"], json!(seed.external_through), "{again}");
}

#[test]
fn a_damaged_mirror_object_is_renewed_from_the_tier() {
    let temp = workspace();
    let seed = seed_tier(&temp, 8);
    let mirror = temp.path().join("mirror");
    fs::create_dir(&mirror).unwrap();
    repair(&seed, &mirror, &[]);

    let name = range_objects(&mirror)
        .first()
        .expect("mirror object")
        .clone();
    let path = mirror.join(&name);
    let original = damage(&path);
    let size = original.len() as u64;

    let report = repair(&seed, &mirror, &[]);
    assert_report(&seed, &report);
    assert_eq!(report["created"], json!(0), "{report}");
    assert_eq!(report["repaired_mirror"], json!(1), "{report}");
    assert_eq!(report["repaired_primary"], json!(0), "{report}");
    assert_eq!(report["primary_read_bytes"], seed.external_bytes);
    assert_eq!(report["mirror_read_bytes"], seed.external_bytes + size);
    assert_eq!(report["written_bytes"], size);
    assert_eq!(report["through"], json!(seed.external_through), "{report}");
    assert!(report["next"].is_null(), "{report}");
    assert_eq!(fs::read(&path).unwrap(), original, "mirror was renewed");
}

#[test]
fn a_damaged_primary_range_is_renewed_from_the_mirror() {
    let temp = workspace();
    let seed = seed_tier(&temp, 8);
    let mirror = temp.path().join("mirror");
    fs::create_dir(&mirror).unwrap();
    repair(&seed, &mirror, &[]);

    let name = range_objects(&seed.tier)
        .first()
        .expect("primary range")
        .clone();
    let path = seed.tier.join(&name);
    let original = damage(&path);
    let size = original.len() as u64;

    let report = repair(&seed, &mirror, &[]);
    assert_report(&seed, &report);
    assert_eq!(report["created"], json!(0), "{report}");
    assert_eq!(report["repaired_primary"], json!(1), "{report}");
    assert_eq!(report["repaired_mirror"], json!(0), "{report}");
    assert_eq!(report["primary_read_bytes"], seed.external_bytes + size);
    assert_eq!(report["mirror_read_bytes"], seed.external_bytes);
    assert_eq!(report["written_bytes"], size);
    assert_eq!(
        fs::read(&path).unwrap(),
        original,
        "primary was renewed from the mirror"
    );

    // Ordinary reads answer exactly again after the offline repair.
    let point = cli(&[
        "point",
        seed.root.to_str().unwrap(),
        "seed-doc-1",
        "--tier-dir",
        seed.tier.to_str().unwrap(),
    ]);
    assert_eq!(point["operation"]["payload"], json!("seeded document 1"));
    assert_eq!(point["id"]["transaction"], json!(1));
}

#[test]
fn a_bounded_pass_reports_the_next_range_endpoint() {
    let temp = workspace();
    let seed = seed_tier(&temp, 8);
    let mirror = temp.path().join("mirror");
    fs::create_dir(&mirror).unwrap();

    let first = repair(&seed, &mirror, &["--ranges", "1"]);
    assert_report(&seed, &first);
    assert_eq!(first["after"], json!(0));
    assert_eq!(first["checked_ranges"], json!(1), "{first}");
    assert_eq!(first["created"], json!(1), "{first}");
    assert!(
        first["through"].as_u64().unwrap() < seed.external_through,
        "{first}"
    );
    let next = first["next"].as_u64().expect("next endpoint");
    assert!(next > 0 && next < seed.external_through, "{first}");

    let rest = repair(
        &seed,
        &mirror,
        &[
            "--after",
            &next.to_string(),
            "--ranges",
            "256",
            "--cache-bytes",
            "1048576",
        ],
    );
    assert_report(&seed, &rest);
    assert_eq!(rest["after"], json!(next));
    assert_eq!(rest["created"], json!(seed.external_ranges - 1), "{rest}");
    assert_eq!(rest["through"], json!(seed.external_through), "{rest}");
    assert!(rest["next"].is_null(), "{rest}");
    assert_eq!(range_objects(&mirror).len(), seed.external_ranges as usize);
    assert_eq!(range_bytes(&mirror), seed.external_bytes);

    let done = repair(
        &seed,
        &mirror,
        &["--after", &seed.external_through.to_string()],
    );
    assert_report(&seed, &done);
    assert_eq!(done["after"], json!(seed.external_through));
    assert_eq!(done["through"], json!(seed.external_through));
    assert!(done["next"].is_null(), "{done}");
    assert_eq!(done["created"], json!(0), "{done}");
    assert_eq!(done["repaired_primary"], json!(0), "{done}");
    assert_eq!(done["repaired_mirror"], json!(0), "{done}");
    assert_eq!(done["written_bytes"], json!(0), "{done}");
}

#[test]
fn a_non_endpoint_after_is_refused() {
    let temp = workspace();
    let seed = seed_tier(&temp, 8);
    let mirror = temp.path().join("mirror");
    fs::create_dir(&mirror).unwrap();
    let out = run_cli(&[
        "repair-tier",
        seed.root.to_str().unwrap(),
        "--tier-dir",
        seed.tier.to_str().unwrap(),
        "--mirror-dir",
        mirror.to_str().unwrap(),
        "--after",
        "1",
    ]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        !out.stderr.is_empty(),
        "a refusal must explain itself: {out:?}"
    );
    assert!(
        range_objects(&mirror).is_empty(),
        "a refused pass must not write objects"
    );
}
