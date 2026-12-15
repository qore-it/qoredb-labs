//! `repair-pool` parsing: required pool, no `--tier-dir`, tight integers,
//! one-slot bounds and the `--member`/`--source-dir` exclusion. Every refused
//! case exits 2 before an engine open.

use std::fs;
use std::process::Output;

use crate::harness::*;
use crate::support::*;

fn repair(pool: &str, tail: &[&str]) -> Output {
    let mut argv: Vec<&str> = vec!["repair-pool", "missing", "--tier-pool", pool];
    argv.extend_from_slice(tail);
    run_cli(&argv)
}

fn assert_refused(output: &Output, context: &str) {
    assert_eq!(
        output.status.code(),
        Some(2),
        "{context} was not refused before open: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn repair_pool_requires_its_pool_and_rejects_foreign_flags() {
    assert_refused(&run_cli(&["repair-pool", "missing"]), "missing --tier-pool");
    assert_refused(
        &run_cli(&["repair-pool", "missing", "--tier-pool="]),
        "empty --tier-pool",
    );
    assert_refused(
        &run_cli(&["repair-pool", "missing", "--tier-pool"]),
        "--tier-pool without value",
    );

    let temp = workspace();
    let pool = slot_pool(&temp, "pool");
    let pool = path_of(&pool);
    let source = temp.path().join("source");
    fs::create_dir(&source).expect("source directory");
    let source = path_of(&source);
    let cases: &[(&[&str], &str)] = &[
        (&["--tier-dir", "/tmp/x"], "--tier-dir"),
        (&["--tier-paused"], "--tier-paused"),
        (&["--mirror-dir", "/tmp/x"], "--mirror-dir"),
        (&["--tier-read", "whole"], "--tier-read"),
        (&["extra"], "extra positional"),
        (&["--pretty=yes"], "value on a switch"),
    ];
    for (tail, label) in cases {
        assert_refused(&repair(pool, tail), label);
    }
    assert_refused(
        &repair(pool, &["--member", "1", "--source-dir", source]),
        "member+source-dir",
    );
    assert_refused(&repair(pool, &["--source-dir="]), "empty --source-dir");
}

#[test]
fn donor_flags_are_validated_before_open() {
    let temp = workspace();
    let pool = slot_pool(&temp, "pool");
    let pool = path_of(&pool);
    let refused: &[&[&str]] = &[
        &["--donors", "balanced"],
        &["--donors", "first"],
        &["--donors", "bogus", "--member", "1"],
        &["--donor-load", "0,0,0,0,0,0,0,0"],
        &[
            "--donors",
            "first",
            "--member",
            "1",
            "--donor-load",
            "0,0,0,0,0,0,0,0",
        ],
        &[
            "--donors",
            "balanced",
            "--member",
            "1",
            "--donor-load",
            "0,0,0,0,0,0,0",
        ],
        &[
            "--donors",
            "balanced",
            "--member",
            "1",
            "--donor-load",
            "0,0,0,0,0,0,0,0,0",
        ],
        &[
            "--donors",
            "balanced",
            "--member",
            "1",
            "--donor-load",
            "0,0,0,0,0,0,0,",
        ],
        &[
            "--donors",
            "balanced",
            "--member",
            "1",
            "--donor-load",
            "0,0,0,0,0,0,0, 0",
        ],
        &[
            "--donors",
            "balanced",
            "--member",
            "1",
            "--donor-load",
            "+1,0,0,0,0,0,0,0",
        ],
        &[
            "--donors",
            "balanced",
            "--member",
            "1",
            "--donor-load",
            "-1,0,0,0,0,0,0,0",
        ],
        &[
            "--donors",
            "balanced",
            "--member",
            "1",
            "--donor-load",
            "1_0,0,0,0,0,0,0,0",
        ],
        &[
            "--donors",
            "balanced",
            "--member",
            "1",
            "--donor-load",
            "18446744073709551616,0,0,0,0,0,0,0",
        ],
        &[
            "--donors",
            "balanced",
            "--member",
            "1",
            "--donor-load",
            "1.0,0,0,0,0,0,0,0",
        ],
        &["--donors", "balanced", "--member", "1", "--donor-load="],
    ];
    for tail in refused {
        assert_refused(&repair(pool, tail), &format!("{tail:?}"));
    }
    for tail in [
        &["--member", "1", "--donors", "first"][..],
        &["--member", "1", "--donors", "balanced"][..],
        &[
            "--member",
            "1",
            "--donors",
            "balanced",
            "--donor-load",
            "0,0,0,0,0,0,0,0",
        ][..],
    ] {
        let output = repair(pool, tail);
        assert_ne!(
            output.status.code(),
            Some(2),
            "{tail:?} was refused during parsing: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let help = run_cli(&["help", "repair-pool"]);
    assert_success(&help, "help repair-pool");
    let text = String::from_utf8(help.stdout).expect("utf-8 help");
    for needle in ["--donors first|balanced", "--donor-load", "placement order"] {
        assert!(text.contains(needle), "help repair-pool misses {needle}");
    }
}

#[test]
fn repair_pool_parses_ranges_member_and_after_tightly() {
    let temp = workspace();
    let pool = slot_pool(&temp, "pool");
    let pool = path_of(&pool);
    let refused: &[&[&str]] = &[
        &["--ranges", "0"],
        &["--ranges", "257"],
        &["--ranges=+16"],
        &["--ranges=1_6"],
        &["--ranges="],
        &["--ranges", "16.0"],
        &["--ranges", " 16"],
        &["--after=+1"],
        &["--after=-1"],
        &["--after=1_0"],
        &["--after="],
        &["--after", "18446744073709551616"],
        &["--member", "8"],
        &["--member", "9"],
        &["--member=+1"],
        &["--member=-1"],
        &["--member="],
        &["--member", "1.0"],
        &["--member", " 1"],
    ];
    for tail in refused {
        assert_refused(&repair(pool, tail), &format!("{tail:?}"));
    }
}
