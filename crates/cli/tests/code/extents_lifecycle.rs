//! Grouped extent lifecycle: the width is refused once a conventional prefix
//! exists, a parallel scrub repairs a damaged group, a degraded handback holds
//! and then returns one group, a backup stays self-contained, and an offline
//! repair must cover whole groups.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::extent_support::*;
use crate::harness::*;
use crate::support::*;
use crate::wire::{Client, graceful_shutdown};

fn stop(server: &mut Server, client: &mut Client) {
    assert!(graceful_shutdown(client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

/// Polls the scrub status until the predicate holds, bounded by wall clock.
fn wait_scrub(client: &mut Client, settled: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let state = client.ok(json!({"op": "code_scrub"}));
        if settled(&state) {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "the grouped scrub did not settle within 60s: {state}"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn with_parallel_scrub(spec: ServeSpec, interval_ms: u64, batch: usize, lanes: usize) -> ServeSpec {
    let mut spec = spec;
    spec.extra.push("--code-scrub-ms".into());
    spec.extra.push(interval_ms.to_string().into());
    spec.extra.push("--code-scrub-batch".into());
    spec.extra.push(batch.to_string().into());
    spec.extra.push("--code-scrub-lanes".into());
    spec.extra.push(lanes.to_string().into());
    spec
}

struct RemovedFile {
    slot: usize,
    name: std::ffi::OsString,
    bytes: Vec<u8>,
}

fn remove_one_group_file(code: &Path) -> RemovedFile {
    let slot = (0..SLOTS)
        .find(|slot| !slot_shards(code, *slot).is_empty())
        .expect("the grouped prefix holds a file");
    let file = slot_shards(code, slot)
        .into_iter()
        .next()
        .expect("a grouped file");
    let removed = RemovedFile {
        slot,
        name: file.file_name().expect("grouped name").to_owned(),
        bytes: fs::read(&file).expect("read the grouped file to remove"),
    };
    fs::remove_file(&file).expect("remove one grouped file");
    removed
}

fn assert_restored(code: &Path, removed: &RemovedFile) {
    let restored = slot_shards(code, removed.slot)
        .into_iter()
        .find(|file| file.file_name() == Some(removed.name.as_os_str()))
        .unwrap_or_else(|| panic!("slot-{} did not regain the grouped file", removed.slot));
    assert_eq!(
        fs::read(&restored).expect("read the restored grouped file"),
        removed.bytes,
        "the rewritten grouped file is not the verified original"
    );
}

#[test]
fn a_grouped_width_is_refused_after_a_conventional_transfer() {
    let temp = workspace();
    let seeded = seed_code(&temp, 4);
    let socket = temp.path().join("late-extents.sock");
    let failed = Server::start_expect_exit(
        &ServeSpec::new(&seeded.root, &socket)
            .tier_code(&seeded.code, None, true)
            .extents(4),
        Duration::from_secs(15),
    );
    assert_eq!(
        failed.status.code(),
        Some(1),
        "a committed conventional prefix must refuse a new layout: {}",
        failed.stderr
    );
    assert!(
        !failed.stderr.trim().is_empty(),
        "the refusal carried no reason"
    );
    assert!(!socket.exists(), "a refused serve must not bind");
}

#[test]
fn a_parallel_scrub_repairs_a_damaged_group() {
    let temp = workspace();
    let grouped = seed_grouped(&temp, 16, 2);
    assert_eq!(grouped.ranges, 8, "two rows per sealed range");
    let removed = remove_one_group_file(&grouped.code);

    let socket = temp.path().join("parallel-scrub.sock");
    let mut server = Server::start(&with_parallel_scrub(
        ServeSpec::new(&grouped.root, &socket).tier_code(&grouped.code, None, false),
        25,
        2,
        2,
    ));
    assert_eq!(server.ready["code_scrub_ms"], json!(25), "{}", server.ready);
    assert_eq!(
        server.ready["code_scrub_batch"],
        json!(2),
        "a batch above one is echoed: {}",
        server.ready
    );
    assert_eq!(
        server.ready["code_scrub_lanes"],
        json!(2),
        "the lanes are echoed with the batch: {}",
        server.ready
    );
    assert_eq!(
        server.ready["code_extent_ranges"],
        json!(2),
        "{}",
        server.ready
    );

    let mut client = Client::connect(&socket).expect("connect parallel scrub");
    let state = wait_scrub(&mut client, |state| {
        state["verified_ranges"] == json!(grouped.ranges)
    });
    assert_eq!(state["held_group"], Value::Null, "{state}");
    assert_eq!(state["target_ranges"], json!(grouped.ranges), "{state}");
    assert!(
        count(&state["work"]["scanned_ranges"], "scanned_ranges") >= grouped.ranges,
        "the grouped sweep covered less than its prefix: {state}"
    );
    assert!(count(&state["passes"], "passes") >= 1, "{state}");

    let workers = workers_of(&mut client);
    assert_workers(&workers);
    assert_eq!(workers["scrub_batch"], json!(2), "{workers}");
    assert_eq!(workers["scrub_lanes"], json!(2), "{workers}");
    assert!(
        count(&workers["max_batch_units"], "max_batch_units") <= 2,
        "a turn is bounded by the batch: {workers}"
    );
    assert_restored(&grouped.code, &removed);
    assert_server_points(&mut client, grouped.transactions);
    stop(&mut server, &mut client);
}

#[test]
fn a_degraded_handback_holds_one_group_and_returns_it() {
    let temp = workspace();
    let grouped = seed_grouped(&temp, 8, 2);
    let pair = (0..PAIRS)
        .find(|pair| {
            !slot_shards(&grouped.code, pair * 2).is_empty()
                || !slot_shards(&grouped.code, pair * 2 + 1).is_empty()
        })
        .expect("the grouped prefix populates a pair");
    let first = remove_slot_dir(&grouped.code, pair * 2);
    let second = remove_slot_dir(&grouped.code, pair * 2 + 1);

    let socket = temp.path().join("handback.sock");
    let mut server = Server::start(&with_parallel_scrub(
        ServeSpec::new(&grouped.root, &socket).tier_code(&grouped.code, None, true),
        25,
        1,
        1,
    ));
    let mut client = Client::connect(&socket).expect("connect handback");
    let waiting = wait_scrub(&mut client, |state| state["phase"] == json!("waiting"));
    assert_eq!(waiting["held_group"], json!(pair as u64), "{waiting}");
    assert_eq!(
        waiting["passes"],
        json!(0),
        "no range is credited: {waiting}"
    );
    assert_eq!(waiting["verified_ranges"], json!(0), "{waiting}");

    restore_slot_dir(&grouped.code, &first, pair * 2);
    restore_slot_dir(&grouped.code, &second, pair * 2 + 1);
    assert_eq!(
        client.ok(json!({"op": "code_scrub_return", "group": pair})),
        json!(true),
        "a restored group must be admitted"
    );
    let returned = wait_scrub(&mut client, |state| state["phase"] == json!("complete"));
    assert_eq!(
        returned["verified_ranges"],
        json!(grouped.ranges),
        "the returned group was not verified: {returned}"
    );
    assert_server_points(&mut client, grouped.transactions);
    stop(&mut server, &mut client);
}

#[test]
fn backup_restores_a_grouped_prefix_without_the_pool() {
    let temp = workspace();
    let grouped = seed_grouped(&temp, 8, 2);
    let before = describe(&grouped.code);
    let package = temp.path().join("grouped-package");
    let report = code_cli("backup", &grouped.root, &grouped.code, &[path_of(&package)]);
    assert!(report.is_object(), "{report}");
    assert_eq!(
        describe(&grouped.code),
        before,
        "the backup mutated the grouped pool"
    );

    let verified = cli(&["verify", path_of(&package)]);
    assert!(verified.is_object(), "{verified}");
    let restored = temp.path().join("grouped-restored");
    let restored_report = cli(&["restore", path_of(&package), path_of(&restored)]);
    assert!(restored_report.is_object(), "{restored_report}");
    let info = cli(&["status", path_of(&restored)]);
    assert_eq!(info["head"], json!(grouped.transactions), "{info}");
    let document = cli(&["point", path_of(&restored), "code-doc-1"]);
    assert_eq!(
        document["operation"]["payload"],
        json!("code document 1"),
        "{document}"
    );
}

#[test]
fn an_offline_repair_must_cover_whole_groups() {
    let temp = workspace();
    let grouped = seed_grouped(&temp, 16, 4);
    let root = path_of(&grouped.root);
    let code = path_of(&grouped.code);

    // A pass starts on an extent boundary and stops only between extents, so an
    // unaligned start or a request shorter than one whole group is refused.
    for tail in [
        vec!["--ranges", "2"],
        vec!["--after", "1", "--ranges", "4"],
        vec!["--after", "2", "--ranges", "8"],
    ] {
        let mut argv: Vec<&str> = vec!["repair-code", root, "--tier-code", code];
        argv.extend_from_slice(&tail);
        let output = run_cli(&argv);
        assert!(
            !output.status.success(),
            "{tail:?} was not refused for a width-four prefix: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(
            !String::from_utf8_lossy(&output.stderr).trim().is_empty(),
            "{tail:?} was refused without a reason"
        );
    }

    let removed = remove_one_group_file(&grouped.code);
    let bounded = code_cli(
        "repair-code",
        &grouped.root,
        &grouped.code,
        &["--ranges", "6"],
    );
    assert_eq!(bounded["after"], json!(0), "{bounded}");
    assert_eq!(
        bounded["scanned_ranges"],
        json!(4),
        "a pass covers one whole group and stops: {bounded}"
    );
    assert_eq!(
        bounded["next"], bounded["through"],
        "the next pass resumes at the group boundary it reached: {bounded}"
    );

    let report = code_cli(
        "repair-code",
        &grouped.root,
        &grouped.code,
        &["--ranges", "8"],
    );
    assert_eq!(report["after"], json!(0), "{report}");
    assert_eq!(report["next"], Value::Null, "{report}");
    assert_eq!(
        report["scanned_ranges"],
        json!(grouped.ranges),
        "both groups were covered: {report}"
    );
    assert_restored(&grouped.code, &removed);
    let state = extent_status(&grouped.root, &grouped.code);
    assert_extent_status(&state);
    assert_qex_matches(&grouped.code, &state);
    let document = code_cli("point", &grouped.root, &grouped.code, &["code-doc-16"]);
    assert_eq!(
        document["operation"]["payload"],
        json!("code document 16"),
        "{document}"
    );
}
