//! `repair-code` parsing: required code root, no `--tier-dir` or `--tier-pool`,
//! tight integers, pair bounds, the group/withhold/source exclusions and the
//! help text. Every refused case exits 2 before an engine open.

use std::fs;
use std::process::Output;

use crate::harness::*;
use crate::support::*;

fn repair(code: &str, tail: &[&str]) -> Output {
    let mut argv: Vec<&str> = vec!["repair-code", "missing", "--tier-code", code];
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

fn assert_accepted(output: &Output, context: &str) {
    assert_ne!(
        output.status.code(),
        Some(2),
        "{context} was refused during parsing: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn repair_code_requires_its_root_and_rejects_foreign_flags() {
    assert_refused(&run_cli(&["repair-code", "missing"]), "missing --tier-code");
    assert_refused(
        &run_cli(&["repair-code", "missing", "--tier-code="]),
        "empty --tier-code",
    );
    assert_refused(
        &run_cli(&["repair-code", "missing", "--tier-code"]),
        "--tier-code without value",
    );

    let temp = workspace();
    let code = code_root(&temp, "code");
    let code = path_of(&code);
    let source = temp.path().join("source");
    fs::create_dir(&source).expect("source directory");
    let source = path_of(&source);
    let cases: &[(&[&str], &str)] = &[
        (&["--tier-dir", "/tmp/x"], "--tier-dir"),
        (&["--tier-pool", "/tmp/x"], "--tier-pool"),
        (&["--tier-paused"], "--tier-paused"),
        (&["--mirror-dir", "/tmp/x"], "--mirror-dir"),
        (&["--tier-read", "whole"], "--tier-read"),
        (&["--member", "1"], "--member"),
        (&["extra"], "extra positional"),
        (&["--pretty=yes"], "value on a switch"),
    ];
    for (tail, label) in cases {
        assert_refused(&repair(code, tail), label);
    }
    assert_refused(
        &repair(code, &["--group", "1", "--source-dir", source]),
        "group+source-dir",
    );
    assert_refused(&repair(code, &["--source-dir="]), "empty --source-dir");
    assert_refused(
        &repair(code, &["--withhold", "2"]),
        "withhold without group",
    );
    assert_refused(&repair(code, &["--group="]), "empty --group");
    assert_refused(&repair(code, &["--withhold="]), "empty --withhold");
    assert_refused(
        &repair(code, &["--group", "2", "--withhold", "2"]),
        "identical group and withhold",
    );
}

#[test]
fn group_and_withhold_stay_inside_four_pairs() {
    let temp = workspace();
    let code = code_root(&temp, "code");
    let code = path_of(&code);
    let refused: &[&[&str]] = &[
        &["--group", "4"],
        &["--group", "9"],
        &["--group=+1"],
        &["--group=-1"],
        &["--group", "1.0"],
        &["--group", " 1"],
        &["--group", "18446744073709551616"],
        &["--withhold", "4"],
        &["--withhold", "9"],
        &["--withhold=+2"],
        &["--withhold=-2"],
        &["--withhold", "2.0"],
        &["--group", "1", "--withhold", "4"],
    ];
    for tail in refused {
        assert_refused(&repair(code, tail), &format!("{tail:?}"));
    }
    for pair in 0..4 {
        let group = pair.to_string();
        assert_accepted(&repair(code, &["--group", group.as_str()]), "a valid group");
        let withhold = ((pair + 1) % 4).to_string();
        assert_accepted(
            &repair(
                code,
                &["--group", group.as_str(), "--withhold", withhold.as_str()],
            ),
            "a valid distinct withhold",
        );
    }
    let source = temp.path().join("source");
    fs::create_dir(&source).expect("source directory");
    assert_accepted(
        &repair(code, &["--source-dir", path_of(&source)]),
        "source-dir alone",
    );
}

#[test]
fn repair_code_parses_ranges_and_after_tightly() {
    let temp = workspace();
    let code = code_root(&temp, "code");
    let code = path_of(&code);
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
        &["--cache-bytes="],
    ];
    for tail in refused {
        assert_refused(&repair(code, tail), &format!("{tail:?}"));
    }
    assert_accepted(&repair(code, &["--ranges", "1"]), "--ranges 1");
    assert_accepted(&repair(code, &["--ranges", "256"]), "--ranges 256");
    assert_accepted(&repair(code, &["--after", "0"]), "--after 0");
    assert_accepted(&repair(code, &["--cache-bytes", "1048576"]), "cache bytes");
}

#[test]
fn repair_code_help_documents_the_layout_and_the_modes() {
    let help = run_cli(&["help", "repair-code"]);
    assert_success(&help, "help repair-code");
    let text = String::from_utf8(help.stdout).expect("utf-8 help");
    for needle in [
        "--tier-code DIR",
        "--source-dir DIR",
        "--group G",
        "--withhold H",
        "0..=3",
        "0x11d",
        "ceil(length/2)",
        "slot-0..slot-7",
        "different pairs",
        "shard_bytes",
        "pair_rejections",
    ] {
        assert!(text.contains(needle), "help repair-code misses {needle}");
    }
    assert!(
        !text.contains("--member N"),
        "repair-code help still advertises --member"
    );

    let global = run_cli(&["help"]);
    assert_success(&global, "help");
    let text = String::from_utf8(global.stdout).expect("utf-8 help");
    for needle in ["repair-code", "--tier-code DIR", "tier_code true"] {
        assert!(text.contains(needle), "global help misses {needle}");
    }
}
