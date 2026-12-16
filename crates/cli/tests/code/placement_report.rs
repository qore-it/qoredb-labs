//! Read-only coded placement report, the attachment requirement, and the
//! portable restore that drops the placement.

use std::fs;

use serde_json::{Value, json};

use crate::harness::*;
use crate::layout::*;
use crate::shards::expected_slots;
use crate::support::*;
use crate::wire::*;

#[test]
fn status_and_requests_report_the_same_thirteen_fields() {
    let temp = workspace();
    let seeded = seed_placed(&temp, 8, Some("balanced"));
    let objects = placed_objects(&seeded.code, seeded.external_ranges);
    assert_ordinals(&objects, &[0, 1, 2, 3]);

    let report = placement_status(&seeded.root, &seeded.code);
    assert_placement_status(&report);
    assert_eq!(report["mode"], json!("balanced"), "{report}");
    assert_eq!(report["durable"], json!(true), "{report}");
    assert_eq!(report["marker_bytes"], json!(108), "{report}");
    assert_eq!(report["enabled"], json!(true), "{report}");
    assert_eq!(
        report["external_ranges"],
        json!(seeded.external_ranges),
        "{report}"
    );
    assert_loads(&report, &objects);

    let before = fingerprint(&seeded.code);
    let repeated = placement_status(&seeded.root, &seeded.code);
    assert_eq!(repeated, report, "the read-only report moved its values");
    assert_eq!(
        fingerprint(&seeded.code),
        before,
        "the read-only report touched the code pool"
    );

    let socket = temp.path().join("report.sock");
    let mut server = Server::start(&placement_spec(&seeded.root, &socket, &seeded.code));
    assert_eq!(
        server.ready["code_placement"],
        json!("balanced"),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("connect report");
    let live = client.ok(json!({"op": "code_placement"}));
    assert_eq!(live, report, "the live request differs from status");
    assert_placement_status(&live);

    let document = temp.path().join("placement.json");
    fs::write(&document, "{\"op\":\"code_placement\"}").expect("write placement request");
    let requested = cli(&["request", "--socket", path_of(&socket), path_of(&document)]);
    assert_eq!(
        requested, report,
        "the request document differs from status"
    );
    stop_server(&mut server, &mut client);
}

#[test]
fn placement_status_requires_the_coded_attachment() {
    let temp = workspace();
    let seeded = seed_placed(&temp, 4, Some("cycle"));
    let root = path_of(&seeded.root);
    let code = path_of(&seeded.code);
    let cases: &[&[&str]] = &[
        &["status", root, "--code-layout"],
        &["status", root, "--code-layout", "--tier"],
        &["status", root, "--code-layout", "--partitions"],
        &["status", root, "--code-layout", "--frame-index"],
        &["status", root, "--code-layout", "--tier-pool", code],
        &["status", root, "--code-layout", "--tier-dir", code],
        &["status", root, "--code-layout", "--tier-code="],
    ];
    for args in cases {
        let output = run_cli(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
    }
}

#[test]
fn a_portable_backup_restores_and_resets_the_placement() {
    let temp = workspace();
    let seeded = seed_placed(&temp, 6, Some("cycle"));
    let before = placed_objects(&seeded.code, seeded.external_ranges);
    assert_ordinals(&before, &[0, 1, 2]);

    let package = temp.path().join("package");
    let report = code_cli("backup", &seeded.root, &seeded.code, &[path_of(&package)]);
    assert!(report.is_object(), "{report}");
    let verified = cli(&["verify", path_of(&package)]);
    assert!(verified.is_object(), "{verified}");

    let restored = temp.path().join("restored");
    let restored_report = cli(&["restore", path_of(&package), path_of(&restored)]);
    assert!(restored_report.is_object(), "{restored_report}");
    let info = cli(&["status", path_of(&restored)]);
    assert_eq!(info["head"], json!(seeded.transactions), "{info}");
    let document = cli(&["point", path_of(&restored), "code-doc-1"]);
    assert_eq!(
        document["operation"]["payload"],
        json!("code document 1"),
        "{document}"
    );

    let local_socket = temp.path().join("restored-local.sock");
    let mut server = Server::start(&ServeSpec::new(&restored, &local_socket));
    assert_eq!(
        server.ready["code_placement"],
        Value::Null,
        "a restored local store has no placement: {}",
        server.ready
    );
    let mut client = Client::connect(&local_socket).expect("connect restored");
    stop_server(&mut server, &mut client);

    let code = code_root(&temp, "restored-code");
    let socket = temp.path().join("restored-code.sock");
    let mut server = Server::start(
        &ServeSpec::new(&restored, &socket)
            .partition(2, 0, 1)
            .tier_code(&code, Some(5), false),
    );
    assert_eq!(
        server.ready["code_placement"],
        json!("digest"),
        "restore must reset the placement: {}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("connect restored code");
    for index in seeded.transactions + 1..=seeded.transactions + 2 {
        let (entity, payload) = seed_document(index);
        let sequence = client.ok(commit(
            &format!("restored-{index}"),
            vec![put_at(&entity, index as i64, &payload)],
        ))["sequence"]
            .as_u64()
            .expect("commit sequence");
        assert_eq!(sequence, index);
    }
    let head = seeded.transactions + 2;
    wait(&mut client, json!({"op": "tier_code"}), |state| {
        state["external_through"] == json!(head) && state["external_ranges"] == json!(4)
    });
    stop_server(&mut server, &mut client);

    let status = placement_status(&restored, &code);
    assert_placement_status(&status);
    assert_eq!(status["mode"], json!("digest"), "{status}");
    assert_eq!(status["durable"], json!(false), "{status}");
    assert_eq!(status["marker_bytes"], json!(0), "{status}");
    let placed = placed_objects(&code, 4);
    assert_ordinals(&placed, &[0, 1, 2, 3]);
    for object in &placed {
        let mut found = object.slots.to_vec();
        let mut digest = expected_slots(&object.whole).to_vec();
        found.sort_unstable();
        digest.sort_unstable();
        assert_eq!(
            found, digest,
            "{} is not on the digest rotation",
            object.name
        );
    }
}

#[test]
fn older_command_help_contracts_are_unchanged_and_new_flags_are_documented() {
    let serve = run_cli(&["help", "serve"]);
    assert_success(&serve, "help serve");
    let text = String::from_utf8(serve.stdout).expect("utf-8 serve help");
    for needle in [
        "--tier-code DIR",
        "--tier-read whole|frame|auto",
        "--frame-packing independent|temporal|planned|adaptive",
        "--mirror-dir DIR",
        "--no-trim",
        "sealed range",
        "--code-placement digest|cycle|balanced",
        "108-byte durable marker",
        "Older operators cannot open that store",
    ] {
        assert!(text.contains(needle), "serve help misses {needle}");
    }

    let status = String::from_utf8(run_cli(&["help", "status"]).stdout).expect("status help");
    for needle in [
        "--code-layout",
        "--tier-code",
        "bucket_bytes",
        "peak_link_bytes",
        "mutually exclusive",
    ] {
        assert!(status.contains(needle), "status help misses {needle}");
    }

    let request = String::from_utf8(run_cli(&["help", "request"]).stdout).expect("request help");
    for needle in ["tier_code", "code_placement", "durable", "bucket_bytes"] {
        assert!(request.contains(needle), "request help misses {needle}");
    }

    let repair = String::from_utf8(run_cli(&["help", "repair-code"]).stdout).expect("repair help");
    for needle in [
        "--tier-code DIR",
        "--group G",
        "--withhold H",
        "shard_bytes",
    ] {
        assert!(
            repair.contains(needle),
            "repair-code help changed: {needle}"
        );
    }

    let point = String::from_utf8(run_cli(&["help", "point"]).stdout).expect("point help");
    assert!(
        point.starts_with("usage: qoredb point ROOT ENTITY"),
        "point help changed: {point}"
    );
    assert!(
        !point.contains("code-placement"),
        "an older command grew placement flags: {point}"
    );

    let global = String::from_utf8(run_cli(&["help"]).stdout).expect("global help");
    for needle in [
        "repair-code",
        "tier_code true",
        "code_placement",
        "--code-layout",
    ] {
        assert!(global.contains(needle), "global help misses {needle}");
    }
}
