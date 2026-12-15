//! Degraded code bindings and verified seeding: missing slot directories are
//! bounded by affected pairs and need a paused launch, a seeded legacy tier
//! fills an empty code pool, and a degraded pool still backs up.

use std::fs;
use std::time::Duration;

use serde_json::{Value, json};

use crate::harness::*;
use crate::report::{assert_report, member_sum};
use crate::shards::*;
use crate::support::*;
use crate::tier_seed::{SeededTier, seed_tier};
use crate::wire::*;

fn stop(server: &mut Server, client: &mut Client) {
    assert!(graceful_shutdown(client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

fn seed_legacy(temp: &tempfile::TempDir) -> SeededTier {
    let legacy = seed_tier(temp, 4);
    assert!(legacy.external_ranges >= 2, "fixture needs ranges");
    legacy
}

#[test]
fn source_dir_seeds_an_empty_code_pool_without_mutating_it() {
    let temp = workspace();
    let legacy = seed_legacy(&temp);
    let before = fingerprint(&legacy.tier);
    assert!(!before.is_empty(), "legacy primary must hold objects");

    let code = code_root(&temp, "seed-code");
    let report = code_cli(
        "repair-code",
        &legacy.root,
        &code,
        &["--source-dir", path_of(&legacy.tier), "--ranges", "256"],
    );
    assert_report(&report);
    assert_eq!(report["group"], Value::Null, "{report}");
    assert_eq!(report["withhold"], Value::Null, "{report}");
    assert!(report["next"].is_null(), "the prefix is complete: {report}");
    assert_eq!(
        report["scanned_ranges"],
        json!(legacy.external_ranges),
        "{report}"
    );
    assert!(
        report["source_read_bytes"].as_u64().unwrap_or(0) > 0,
        "seeding must read the verified source: {report}"
    );
    assert_eq!(
        member_sum(&report, "created"),
        4 * legacy.external_ranges,
        "each seeded range gets four shards: {report}"
    );
    assert_four_shards(&code, legacy.external_ranges);
    assert_eq!(
        fingerprint(&legacy.tier),
        before,
        "repair mutated the read-only legacy source"
    );

    let document = code_cli("point", &legacy.root, &code, &["seed-doc-1"]);
    assert_eq!(
        document["operation"]["payload"],
        json!("seeded document 1"),
        "{document}"
    );
    let status = code_cli("status", &legacy.root, &code, &["--tier"]);
    assert_eq!(status["available_mask"], json!(255), "{status}");
    assert_eq!(status["shards"], json!(4), "{status}");
    assert_eq!(
        status["external_through"],
        json!(legacy.external_through),
        "{status}"
    );

    let socket = temp.path().join("seeded.sock");
    let mut server =
        Server::start(&ServeSpec::new(&legacy.root, &socket).tier_code(&code, Some(5), false));
    let mut client = Client::connect(&socket).expect("connect seeded code");
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

#[test]
fn missing_slot_directories_allow_two_affected_pairs_paused_only() {
    let temp = workspace();
    let seeded = seed_code(&temp, 8);
    let (root, code) = (&seeded.root, &seeded.code);
    let populated = nonempty_slots(code);
    assert!(
        populated.len() >= 4,
        "four shards per range must spread across slots: {populated:?}"
    );
    let first = populated[0];
    let first_pair = first / 2;

    let hidden = remove_slot_dir(code, first);
    let refused = Server::start_expect_exit(
        &ServeSpec::new(root, &temp.path().join("moving.sock")).tier_code(code, Some(5), false),
        Duration::from_secs(15),
    );
    assert!(
        !refused.status.success(),
        "a degraded code pool must refuse online transfer: {}",
        refused.stderr
    );
    assert!(
        !temp.path().join("moving.sock").exists(),
        "refused serve must not bind: {}",
        refused.stdout
    );

    let socket = temp.path().join("paused.sock");
    let mut server = Server::start(&ServeSpec::new(root, &socket).tier_code(code, None, true));
    assert_eq!(server.ready["tier_code"], json!(true), "{}", server.ready);
    let mut client = Client::connect(&socket).expect("connect degraded code");
    let state = client.ok(json!({"op": "tier_code"}));
    assert_code_status(&state);
    assert_eq!(state["enabled"], json!(true), "{state}");
    let expected = slot_mask(code);
    assert_eq!(state["available_mask"], json!(expected), "{state}");
    assert_eq!(expected & (1 << first), 0, "slot-{first} is missing");
    assert_server_points(&mut client, seeded.transactions);
    stop(&mut server, &mut client);

    let status = code_cli("status", root, code, &["--tier"]);
    assert_eq!(status["available_mask"], json!(expected), "{status}");

    let repair = code_run("repair-code", root, code, &["--ranges", "256"]);
    assert!(
        !repair.status.success(),
        "a full scrub needs all eight slot directories: {}",
        String::from_utf8_lossy(&repair.stdout)
    );
    fs::remove_dir_all(&hidden).expect("discard removed shards");
    fs::create_dir(slot_dir(code, first)).expect("recreate empty slot");
    let repaired = code_cli("repair-code", root, code, &["--ranges", "256"]);
    assert_report(&repaired);
    let created = member_sum(&repaired, "created");
    assert!(created > 0, "the emptied slot was not reported: {repaired}");
    assert_four_shards(code, seeded.external_ranges);

    let socket = temp.path().join("recovered.sock");
    let mut server = Server::start(&ServeSpec::new(root, &socket).tier_code(code, Some(5), false));
    let mut client = Client::connect(&socket).expect("connect recovered code");
    assert_server_points(&mut client, seeded.transactions);
    stop(&mut server, &mut client);

    let second = *populated
        .iter()
        .find(|slot| **slot / 2 != first_pair)
        .expect("a second populated pair");
    let third = *populated
        .iter()
        .find(|slot| **slot / 2 != first_pair && **slot / 2 != second / 2)
        .expect("a third populated pair");

    remove_slot_dir(code, first);
    remove_slot_dir(code, second);
    let socket = temp.path().join("two-pairs.sock");
    let mut server = Server::start(&ServeSpec::new(root, &socket).tier_code(code, None, true));
    let mut client = Client::connect(&socket).expect("connect two-pair code");
    let state = client.ok(json!({"op": "tier_code"}));
    let mask = slot_mask(code);
    assert_eq!(state["available_mask"], json!(mask), "{state}");
    assert_eq!(mask & (1 << first), 0, "{mask:#x}");
    assert_eq!(mask & (1 << second), 0, "{mask:#x}");
    assert_server_points(&mut client, seeded.transactions);
    stop(&mut server, &mut client);

    remove_slot_dir(code, third);
    let refused = Server::start_expect_exit(
        &ServeSpec::new(root, &temp.path().join("three-pairs.sock")).tier_code(code, None, true),
        Duration::from_secs(15),
    );
    assert!(
        !refused.status.success(),
        "three affected pairs must be refused: {}",
        refused.stderr
    );
}

#[test]
fn a_degraded_code_pool_still_backs_up_and_restores() {
    let temp = workspace();
    let seeded = seed_code(&temp, 4);
    let removed = nonempty_slots(&seeded.code)[0];
    let hidden = remove_slot_dir(&seeded.code, removed);

    let package = temp.path().join("degraded-package");
    let report = code_cli("backup", &seeded.root, &seeded.code, &[path_of(&package)]);
    assert!(report.is_object(), "{report}");
    let restored = temp.path().join("degraded-restored");
    let restored_report = cli(&["restore", path_of(&package), path_of(&restored)]);
    assert!(restored_report.is_object(), "{restored_report}");
    for (entity, payload) in expected_payloads(seeded.transactions) {
        let document = cli(&["point", path_of(&restored), &entity]);
        assert_eq!(
            document["operation"]["payload"],
            json!(payload),
            "{document}"
        );
    }
    restore_slot_dir(&seeded.code, &hidden, removed);
}
