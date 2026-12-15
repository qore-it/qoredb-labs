//! Strict input validation for the pool attachment: help coverage, mutual
//! exclusion, unknown flags and tight integer parsing. Every case is refused
//! with exit code 2 before an engine open is attempted.

use std::fs;

use crate::harness::*;
use crate::support::*;

/// Commands that accept `--tier-dir` must advertise the pool alternative.
const ATTACHED: &[&str] = &[
    "serve",
    "status",
    "recover",
    "pin",
    "point",
    "history",
    "feed",
    "range",
    "audit",
    "fork",
    "branches",
    "subscribe",
    "subscription",
    "poll",
    "ack",
    "index",
    "search",
    "ingest",
    "transact",
    "outcome",
    "import",
    "backup",
    "repair-pool",
];

/// Commands with no external attachment must not mention the pool flag.
const DETACHED: &[&str] = &[
    "init",
    "verify",
    "restore",
    "request",
    "stop",
    "screen",
    "source-check",
    "repair-tier",
];

fn help(command: &str) -> String {
    let output = run_cli(&["help", command]);
    assert_success(&output, "help");
    String::from_utf8(output.stdout).expect("utf-8 help")
}

#[test]
fn pool_flag_is_advertised_exactly_where_it_applies() {
    for command in ATTACHED {
        let text = help(command);
        assert!(
            text.contains("--tier-pool"),
            "help {command} does not mention --tier-pool"
        );
    }
    for command in DETACHED {
        let text = help(command);
        assert!(
            !text.contains("--tier-pool"),
            "help {command} must not mention --tier-pool"
        );
    }
    let general = {
        let output = run_cli(&["help"]);
        assert_success(&output, "help");
        String::from_utf8(output.stdout).expect("utf-8")
    };
    assert!(general.contains("repair-pool"), "{general}");
    assert!(general.contains("--tier-pool"), "{general}");
    assert!(general.contains("tier_pool"), "{general}");
}

#[test]
fn attachment_flags_are_mutually_exclusive_and_values_are_required() {
    let temp = workspace();
    let tier = temp.path().join("tier");
    let pool = temp.path().join("pool");
    let mirror = temp.path().join("mirror");
    for directory in [&tier, &pool, &mirror] {
        fs::create_dir(directory).expect("fixture directory");
    }
    let (tier, pool, mirror) = (path_of(&tier), path_of(&pool), path_of(&mirror));
    let socket = path_of(&temp.path().join("pool.sock")).to_string();
    let socket = socket.as_str();

    let cases: &[&[&str]] = &[
        &[
            "serve",
            "missing",
            "--socket",
            socket,
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &["serve", "missing", "--socket", socket, "--tier-pool="],
        &["serve", "missing", "--socket", socket, "--tier-pool"],
        &[
            "serve",
            "missing",
            "--socket",
            socket,
            "--tier-pool",
            pool,
            "--tier-ms",
            "0",
        ],
        &[
            "serve",
            "missing",
            "--socket",
            socket,
            "--tier-pool",
            pool,
            "--tier-ms",
            "60001",
        ],
        &[
            "serve",
            "missing",
            "--socket",
            socket,
            "--tier-pool",
            pool,
            "--tier-ms",
            "quick",
        ],
        &[
            "serve",
            "missing",
            "--socket",
            socket,
            "--tier-pool",
            pool,
            "--tier-ms",
            "50",
            "--tier-paused",
        ],
        &[
            "serve",
            "missing",
            "--socket",
            socket,
            "--tier-pool",
            pool,
            "--tier-read",
            "bogus",
        ],
        &[
            "serve",
            "missing",
            "--socket",
            socket,
            "--tier-pool",
            pool,
            "--mirror-dir",
            mirror,
        ],
        &[
            "serve",
            "missing",
            "--socket",
            socket,
            "--mirror-dir",
            mirror,
            "--tier-pool",
            pool,
        ],
        &["serve", "missing", "--socket", socket, "--tier-ms", "25"],
        &["status", "missing", "--tier-pool", pool, "--tier-ms", "25"],
        &["status", "missing", "--tier-dir", tier, "--tier-pool", pool],
        &["pin", "missing", "--tier-dir", tier, "--tier-pool", pool],
        &[
            "point",
            "missing",
            "entity",
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &[
            "history",
            "missing",
            "entity",
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &["feed", "missing", "--tier-dir", tier, "--tier-pool", pool],
        &["range", "missing", "--tier-dir", tier, "--tier-pool", pool],
        &["audit", "missing", "--tier-dir", tier, "--tier-pool", pool],
        &[
            "fork",
            "missing",
            "name",
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &[
            "branches",
            "missing",
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &[
            "subscribe",
            "missing",
            "name",
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &[
            "subscription",
            "missing",
            "name",
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &[
            "poll",
            "missing",
            "name",
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &[
            "ack",
            "missing",
            "name",
            "token",
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &["index", "missing", "--tier-dir", tier, "--tier-pool", pool],
        &[
            "search",
            "missing",
            "text",
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &[
            "ingest",
            "missing",
            "input",
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &[
            "transact",
            "missing",
            "input",
            "--at",
            "0",
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &[
            "outcome",
            "missing",
            "id",
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &[
            "import",
            "missing",
            "manifest",
            "cursor",
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &[
            "backup",
            "missing",
            "destination",
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &[
            "recover",
            "missing",
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &[
            "repair-pool",
            "missing",
            "--tier-dir",
            tier,
            "--tier-pool",
            pool,
        ],
        &[
            "repair-tier",
            "missing",
            "--tier-pool",
            pool,
            "--mirror-dir",
            mirror,
        ],
        &["init", "missing", "--tier-pool", pool],
        &["verify", "package", "--tier-pool", pool],
        &["restore", "package", "destination", "--tier-pool", pool],
        &["request", "--socket", socket, "--tier-pool", pool],
        &["screen", "missing", "--tier-pool", pool],
        &[
            "source-check",
            "input",
            "--max-bytes",
            "1",
            "--tier-pool",
            pool,
        ],
    ];
    for args in cases {
        let output = run_cli(args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{args:?} was not refused: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    assert!(!temp.path().join("pool.sock").exists());
}
