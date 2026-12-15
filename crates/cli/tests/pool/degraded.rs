//! Degraded pool bindings: missing slot directories are bounded by affected
//! pairs, serving is paused, damaged and missing files are served by another
//! verified member, and a degraded pool still backs up.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde_json::json;

use crate::harness::*;
use crate::support::*;
use crate::wire::*;

fn stop(server: &mut Server, client: &mut Client) {
    assert!(graceful_shutdown(client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

fn assert_server_points(client: &mut Client, transactions: u64) {
    let cut = client.ok(json!({"op": "pin", "branch": "main"}));
    for (entity, payload) in expected_payloads(transactions) {
        let point = client.ok(json!({
            "op": "point",
            "cut": cut,
            "entity": entity,
            "selector": "latest",
        }));
        assert_eq!(
            point["operation"]["payload"],
            json!(payload),
            "degraded read of {entity} disagreed: {point}"
        );
    }
}

fn serve_refused(
    root: &Path,
    socket: &Path,
    pool: &Path,
    ms: Option<u64>,
    paused: bool,
) -> FailedRun {
    Server::start_expect_exit(
        &ServeSpec::new(root, socket).tier_pool(pool, ms, paused),
        Duration::from_secs(15),
    )
}

fn member_sum(report: &serde_json::Value, field: &str) -> u64 {
    report["members"]
        .as_array()
        .unwrap_or_else(|| panic!("report has no member array: {report}"))
        .iter()
        .map(|member| member[field].as_u64().unwrap_or(0))
        .sum()
}

fn other_pair_slots(pool: &Path, pairs: &[usize]) -> Vec<usize> {
    nonempty_slots(pool)
        .into_iter()
        .filter(|slot| !pairs.contains(&(slot / 2)))
        .collect()
}

#[test]
fn missing_slot_directories_allow_two_affected_pairs_paused_only() {
    let temp = workspace();
    let seeded = seed_pool(&temp, 8);
    let (root, pool) = (&seeded.root, &seeded.pool);
    let ranges = seeded.external_ranges;
    let populated = nonempty_slots(pool);
    assert!(
        populated.len() >= 3,
        "three copies per range must spread across slots: {populated:?}"
    );
    let first = populated[0];
    let first_pair = first / 2;

    let hidden = remove_slot_dir(pool, first);
    let refused = serve_refused(root, &temp.path().join("moving.sock"), pool, Some(5), false);
    assert!(
        !refused.status.success(),
        "a degraded pool must refuse online transfer: {}",
        refused.stderr
    );
    assert!(
        !temp.path().join("moving.sock").exists(),
        "refused serve must not bind: {}",
        refused.stdout
    );

    let socket = temp.path().join("paused.sock");
    let mut server = Server::start(&ServeSpec::new(root, &socket).tier_pool(pool, None, true));
    assert_eq!(server.ready["tier_pool"], json!(true), "{}", server.ready);
    let mut client = Client::connect(&socket).expect("connect degraded pool");
    let state = client.ok(json!({"op": "tier_pool"}));
    assert_pool_status(&state);
    assert_eq!(state["enabled"], json!(true), "{state}");
    let expected = slot_mask(pool);
    assert_eq!(state["available_mask"], json!(expected), "{state}");
    assert_eq!(expected & (1 << first), 0, "slot-{first} is missing");
    assert_server_points(&mut client, seeded.transactions);
    stop(&mut server, &mut client);

    let status = pool_cli("status", root, pool, &["--tier"]);
    assert_eq!(status["available_mask"], json!(expected), "{status}");

    let repair = pool_run("repair-pool", root, pool, &["--ranges", "256"]);
    assert!(
        !repair.status.success(),
        "repair needs all eight slot directories: {}",
        String::from_utf8_lossy(&repair.stdout)
    );
    fs::remove_dir_all(&hidden).expect("discard removed slot copies");
    fs::create_dir(slot_dir(pool, first)).expect("recreate empty slot");
    let repaired = pool_cli("repair-pool", root, pool, &["--ranges", "256"]);
    assert_eq!(repaired["member"], serde_json::Value::Null, "{repaired}");
    let missing = member_sum(&repaired, "missing");
    let created = member_sum(&repaired, "created");
    assert!(missing > 0, "the emptied slot was not reported: {repaired}");
    assert_eq!(
        created, missing,
        "each missing copy is created once: {repaired}"
    );
    assert_three_copies(pool, ranges);

    let socket = temp.path().join("recovered.sock");
    let mut server = Server::start(&ServeSpec::new(root, &socket).tier_pool(pool, Some(5), false));
    let mut client = Client::connect(&socket).expect("connect recovered pool");
    assert_server_points(&mut client, seeded.transactions);
    stop(&mut server, &mut client);

    let second = *other_pair_slots(pool, &[first_pair])
        .first()
        .unwrap_or_else(|| panic!("no second pair populated: {populated:?}"));
    let second_pair = second / 2;
    let third = *other_pair_slots(pool, &[first_pair, second_pair])
        .first()
        .unwrap_or_else(|| panic!("no third pair populated: {populated:?}"));

    remove_slot_dir(pool, first);
    remove_slot_dir(pool, second);
    let socket = temp.path().join("two-pairs.sock");
    let mut server = Server::start(&ServeSpec::new(root, &socket).tier_pool(pool, None, true));
    let mut client = Client::connect(&socket).expect("connect two-pair pool");
    let state = client.ok(json!({"op": "tier_pool"}));
    let mask = slot_mask(pool);
    assert_eq!(state["available_mask"], json!(mask), "{state}");
    assert_eq!(mask & (1 << first), 0, "{mask:#x}");
    assert_eq!(mask & (1 << second), 0, "{mask:#x}");
    assert_server_points(&mut client, seeded.transactions);
    stop(&mut server, &mut client);

    remove_slot_dir(pool, third);
    let refused = serve_refused(
        root,
        &temp.path().join("three-pairs.sock"),
        pool,
        None,
        true,
    );
    assert!(
        !refused.status.success(),
        "three affected pairs must be refused: {}",
        refused.stderr
    );
}

#[test]
fn a_whole_pair_may_disappear_and_is_served_paused() {
    let temp = workspace();
    let seeded = seed_pool(&temp, 6);
    let (root, pool) = (&seeded.root, &seeded.pool);
    let populated = nonempty_slots(pool);
    assert!(!populated.is_empty(), "no slot holds a copy");
    let pair = populated[0] / 2;
    let hidden_left = remove_slot_dir(pool, pair * 2);
    let hidden_right = remove_slot_dir(pool, pair * 2 + 1);

    let refused = serve_refused(
        root,
        &temp.path().join("pair-moving.sock"),
        pool,
        Some(5),
        false,
    );
    assert!(
        !refused.status.success(),
        "a lost pair must refuse online transfer: {}",
        refused.stderr
    );

    let socket = temp.path().join("pair-paused.sock");
    let mut server = Server::start(&ServeSpec::new(root, &socket).tier_pool(pool, None, true));
    let mut client = Client::connect(&socket).expect("connect pair-loss pool");
    let state = client.ok(json!({"op": "tier_pool"}));
    let mask = slot_mask(pool);
    assert_eq!(state["available_mask"], json!(mask), "{state}");
    assert_eq!(mask & (0b11 << (pair * 2)), 0, "{mask:#x}");
    assert_server_points(&mut client, seeded.transactions);
    stop(&mut server, &mut client);

    restore_slot_dir(pool, &hidden_left, pair * 2);
    restore_slot_dir(pool, &hidden_right, pair * 2 + 1);
}

#[test]
fn damaged_and_missing_files_are_served_by_another_verified_member() {
    let temp = workspace();
    let seeded = seed_pool(&temp, 6);
    let (root, pool) = (&seeded.root, &seeded.pool);
    let slots = nonempty_slots(pool);
    assert!(
        slots.len() >= 3,
        "three copies landed in one slot: {slots:?}"
    );
    let corrupt = slots[0];
    let missing = slots[1];
    corrupt_slot(pool, corrupt);
    let victim = slot_files(pool, missing)
        .first()
        .cloned()
        .expect("slot has a file");
    fs::remove_file(&victim).expect("remove one verified copy");

    let socket = temp.path().join("damaged.sock");
    let mut server = Server::start(&ServeSpec::new(root, &socket).tier_pool(pool, None, true));
    let mut client = Client::connect(&socket).expect("connect damaged pool");
    assert_server_points(&mut client, seeded.transactions);
    let state = client.ok(json!({"op": "tier_pool"}));
    assert!(
        state["read_bytes"].as_u64().unwrap_or(0) > 0,
        "degraded reads were not charged: {state}"
    );
    stop(&mut server, &mut client);

    let repaired = pool_cli("repair-pool", root, pool, &["--ranges", "256"]);
    let damaged = member_sum(&repaired, "damaged");
    let missing = member_sum(&repaired, "missing");
    let created = member_sum(&repaired, "created");
    assert!(damaged > 0, "corrupt copies were not detected: {repaired}");
    assert!(missing > 0, "the removed file was not detected: {repaired}");
    assert_eq!(
        created, missing,
        "each missing copy is created once: {repaired}"
    );
    assert_eq!(
        member_sum(&repaired, "repaired"),
        damaged,
        "each damaged copy is renewed in place: {repaired}"
    );
    assert_three_copies(pool, seeded.external_ranges);

    let socket = temp.path().join("moved.sock");
    let mut server = Server::start(&ServeSpec::new(root, &socket).tier_pool(pool, Some(5), false));
    let mut client = Client::connect(&socket).expect("connect repaired pool");
    assert_server_points(&mut client, seeded.transactions);
    stop(&mut server, &mut client);
}

#[test]
fn a_degraded_pool_still_backs_up_and_restores() {
    let temp = workspace();
    let seeded = seed_pool(&temp, 4);
    let (root, pool) = (&seeded.root, &seeded.pool);
    let removed = nonempty_slots(pool)[0];
    let hidden = remove_slot_dir(pool, removed);

    let package = temp.path().join("degraded-package");
    let report = pool_cli("backup", root, pool, &[path_of(&package)]);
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
    restore_slot_dir(pool, &hidden, removed);
}
