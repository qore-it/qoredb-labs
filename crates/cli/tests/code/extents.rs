//! `--code-extent-ranges`, `--code-scrub-batch` and `--code-scrub-lanes`
//! admission: every refused case exits 2 before an engine open, and the help
//! documents the width, the irreversible marker, sparse proofs and the
//! whole-group rules of an offline repair.

use std::fs;
use std::process::Output;

use crate::harness::*;
use crate::support::*;

fn serve(root: &str, socket: &str, tail: &[&str]) -> Output {
    let mut argv: Vec<&str> = vec!["serve", root, "--socket", socket];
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

/// Any other exit means the flags parsed; a missing root then fails to open.
fn assert_accepted(output: &Output, context: &str) {
    assert_ne!(
        output.status.code(),
        Some(2),
        "{context} was refused during parsing: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn stderr_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn extent_width_requires_its_coded_attachment_and_range() {
    let temp = workspace();
    let code = code_root(&temp, "code");
    let code = path_of(&code);
    let tier = temp.path().join("tier");
    fs::create_dir(&tier).expect("tier directory");
    let tier = path_of(&tier);
    let socket_path = temp.path().join("extent.sock");
    let socket = path_of(&socket_path);

    let refused: &[(&[&str], &str)] = &[
        (&["--code-extent-ranges", "4"], "no attachment"),
        (
            &["--tier-dir", tier, "--code-extent-ranges", "4"],
            "strict tier",
        ),
        (
            &["--tier-code", code, "--code-extent-ranges", "1"],
            "width 1",
        ),
        (
            &["--tier-code", code, "--code-extent-ranges", "0"],
            "width 0",
        ),
        (
            &["--tier-code", code, "--code-extent-ranges", "257"],
            "width 257",
        ),
        (
            &["--tier-code", code, "--code-extent-ranges="],
            "empty width",
        ),
        (
            &["--tier-code", code, "--code-extent-ranges", "4.0"],
            "fractional width",
        ),
        (
            &["--tier-code", code, "--code-extent-ranges", "four"],
            "word width",
        ),
    ];
    for (tail, label) in refused {
        let output = serve("missing", socket, tail);
        assert_refused(&output, label);
        let text = stderr_text(&output);
        assert!(
            text.contains("--code-extent-ranges"),
            "{label} did not name the flag: {text}"
        );
    }
    assert!(
        !std::path::Path::new(socket).exists(),
        "a refused serve must not bind"
    );

    let required = serve(
        "missing",
        socket,
        &["--tier-code", code, "--code-extent-ranges", "4"],
    );
    assert_eq!(required.status.code(), Some(1), "{required:?}");
    for width in ["2", "256"] {
        let output = serve(
            "missing",
            socket,
            &["--tier-code", code, "--code-extent-ranges", width],
        );
        assert_accepted(&output, &format!("width {width}"));
    }
}

#[test]
fn scrub_batch_and_lanes_need_an_explicit_interval() {
    let temp = workspace();
    let code = code_root(&temp, "code");
    let code = path_of(&code);
    let socket_path = temp.path().join("scrub.sock");
    let socket = path_of(&socket_path);

    for tail in [
        vec!["--tier-code", code, "--code-scrub-batch", "4"],
        vec!["--tier-code", code, "--code-scrub-lanes", "2"],
    ] {
        let output = serve("missing", socket, &tail);
        assert_refused(&output, &format!("{tail:?}"));
        let text = stderr_text(&output);
        assert!(
            text.contains("--code-scrub-ms"),
            "the missing interval was not named: {text}"
        );
    }

    let tier = temp.path().join("tier");
    fs::create_dir(&tier).expect("tier directory");
    let output = serve(
        "missing",
        socket,
        &[
            "--tier-dir",
            path_of(&tier),
            "--code-scrub-ms",
            "25",
            "--code-scrub-batch",
            "2",
        ],
    );
    assert_refused(&output, "batch on a strict tier");
    assert!(stderr_text(&output).contains("--code-scrub-ms requires --tier-code"));

    let refused: &[&[&str]] = &[
        &["--code-scrub-batch", "0"],
        &["--code-scrub-batch", "257"],
        &["--code-scrub-lanes", "0"],
        &["--code-scrub-lanes", "9"],
        &["--code-scrub-batch", "2", "--code-scrub-lanes", "3"],
        &["--code-scrub-batch", "0", "--code-scrub-lanes", "1"],
        &["--code-scrub-batch="],
        &["--code-scrub-lanes", "two"],
    ];
    for tail in refused {
        let mut argv: Vec<&str> = vec!["--tier-code", code, "--code-scrub-ms", "25"];
        argv.extend_from_slice(tail);
        let output = serve("missing", socket, &argv);
        assert_refused(&output, &format!("{tail:?}"));
        let text = stderr_text(&output);
        assert!(
            text.contains("--code-scrub-batch") || text.contains("--code-scrub-lanes"),
            "the batch or lane flag was not named: {text}"
        );
    }

    for tail in [
        vec!["--code-scrub-batch", "1"],
        vec!["--code-scrub-lanes", "1"],
        vec!["--code-scrub-batch", "256", "--code-scrub-lanes", "8"],
        vec!["--code-scrub-batch", "4", "--code-scrub-lanes", "2"],
    ] {
        let mut argv: Vec<&str> = vec!["--tier-code", code, "--code-scrub-ms", "25"];
        argv.extend_from_slice(&tail);
        let accepted = serve("missing", socket, &argv);
        assert_accepted(&accepted, &format!("{tail:?}"));
    }
}

#[test]
fn status_extent_layout_requires_a_coded_attachment() {
    let temp = workspace();
    let (root, _info) = init_store(&temp);
    let code = code_root(&temp, "code");
    let root = path_of(&root);
    let code = path_of(&code);

    let refused = run_cli(&["status", root, "--extent-layout"]);
    assert_refused(&refused, "--extent-layout without --tier-code");
    assert!(stderr_text(&refused).contains("--extent-layout requires --tier-code"));

    let tier = temp.path().join("tier");
    fs::create_dir(&tier).expect("tier directory");
    let refused = run_cli(&[
        "status",
        root,
        "--extent-layout",
        "--tier-dir",
        path_of(&tier),
    ]);
    assert_refused(&refused, "--extent-layout on a strict tier");

    for other in ["--code-layout", "--partitions", "--tier", "--frame-index"] {
        let refused = run_cli(&[
            "status",
            root,
            "--extent-layout",
            other,
            "--tier-code",
            code,
        ]);
        assert_refused(&refused, &format!("--extent-layout with {other}"));
        assert!(
            stderr_text(&refused).contains("mutually exclusive"),
            "{other} was not exclusive: {}",
            stderr_text(&refused)
        );
    }

    let accepted = run_cli(&["status", "missing", "--extent-layout", "--tier-code", code]);
    assert_accepted(&accepted, "--extent-layout alone");
}

#[test]
fn help_documents_extents_parallel_scrub_and_grouped_repair() {
    let serve = run_cli(&["help", "serve"]);
    assert_success(&serve, "help serve");
    let text = String::from_utf8(serve.stdout).expect("utf-8 serve help");
    for needle in [
        "--code-extent-ranges N",
        "2..=256",
        "<64 hex>.qex",
        "no header",
        "64-byte durable marker",
        "76 reference bytes per range",
        "cannot open such a store",
        "before the first external transfer",
        "inherits the committed layout",
        "whole or auto",
        "code_extent_ranges",
        "--code-scrub-batch N",
        "--code-scrub-lanes N",
        "1..=8",
        "must not exceed batch",
        "code_scrub_batch",
        "code_scrub_lanes",
        "code_workers",
        "max_scrub_us",
    ] {
        assert!(text.contains(needle), "serve help misses {needle}");
    }
    for needle in ["108-byte durable marker", "172-byte durable marker"] {
        assert!(
            text.contains(needle),
            "serve help lost an older marker: {needle}"
        );
    }

    let status = String::from_utf8(run_cli(&["help", "status"]).stdout).expect("status help");
    for needle in [
        "--extent-layout",
        "mutually exclusive",
        "code_extents",
        "width",
        "reference_bytes",
        "64 when durable",
    ] {
        assert!(status.contains(needle), "status help misses {needle}");
    }

    let repair = String::from_utf8(run_cli(&["help", "repair-code"]).stdout).expect("repair help");
    for needle in [
        "whole groups of N ranges",
        "at least one complete group",
        "group boundary",
        "--extent-layout",
    ] {
        assert!(repair.contains(needle), "repair-code help misses {needle}");
    }

    let request = String::from_utf8(run_cli(&["help", "request"]).stdout).expect("request help");
    for needle in [
        "code_extents",
        "code_workers",
        "max_transfer_ranges",
        "max_batch_bytes",
        "max_scrub_us",
    ] {
        assert!(request.contains(needle), "request help misses {needle}");
    }

    let global = String::from_utf8(run_cli(&["help"]).stdout).expect("global help");
    for needle in ["--code-extent-ranges", "--code-scrub-batch", "code_workers"] {
        assert!(global.contains(needle), "global help misses {needle}");
    }
}
