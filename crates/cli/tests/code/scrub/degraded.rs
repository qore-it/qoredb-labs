//! A degraded coded binding with the scrub enabled: one group's directories are
//! missing and another group holds a real missing piece. The automatic pass
//! repairs and verifies the three available groups, then waits for an explicit
//! return of the absent group and never credits it early.

use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::harness::*;
use crate::shards::assert_four_shards;
use crate::support::*;
use crate::wire::Client;

use super::support::{
    assert_not_admitted, assert_scrub_status, count, half_shard_bytes, stop, wait_scrub, with_scrub,
};

#[test]
fn a_degraded_bind_holds_one_group_until_an_explicit_return() {
    let temp = workspace();
    let seeded = seed_code(&temp, 8);
    let ranges = seeded.external_ranges;
    assert!(ranges >= 2, "the fixture needs sealed ranges");
    let half = half_shard_bytes(&seeded.code);
    assert!(half > 0, "the fixture needs shard bytes");
    let held: usize = 0;
    let damaged: usize = 1;

    // W: both directories of one group are gone and their shards are discarded,
    // so only an explicit return can rebuild them.
    let mut hidden: Vec<PathBuf> = Vec::new();
    for slot in [2 * held, 2 * held + 1] {
        hidden.push(remove_slot_dir(&seeded.code, slot));
    }
    // G: one piece is missing inside its replacement directory.
    let (victim_slot, victim) = [2 * damaged, 2 * damaged + 1]
        .into_iter()
        .find_map(|slot| {
            slot_shards(&seeded.code, slot)
                .into_iter()
                .next()
                .map(|file| (slot, file))
        })
        .expect("one assigned shard per group and range");
    let before = fs::read(&victim).expect("read the piece to remove");
    fs::remove_file(&victim).expect("remove the piece");

    let socket = temp.path().join("degraded-scrub.sock");
    let mut server = Server::start(&with_scrub(
        ServeSpec::new(&seeded.root, &socket).tier_code(&seeded.code, None, true),
        100,
    ));
    assert_eq!(
        server.ready["code_scrub_ms"],
        json!(100),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("connect degraded scrub");
    let waiting = wait_scrub(&mut client, |state| state["phase"] == json!("waiting"));
    assert_scrub_status(&waiting);
    assert_eq!(waiting["interval_ms"], json!(100), "{waiting}");
    assert_eq!(waiting["held_group"], json!(held), "{waiting}");
    assert_eq!(waiting["passes"], json!(0), "{waiting}");
    assert_eq!(waiting["verified_through"], json!(0), "{waiting}");
    assert_eq!(waiting["verified_ranges"], json!(0), "{waiting}");
    let scanned = count(&waiting["work"]["scanned_ranges"], "scanned_ranges");
    assert_eq!(scanned, ranges);
    let shard_bytes = count(&waiting["work"]["shard_bytes"], "shard_bytes");
    assert_eq!(shard_bytes, half);
    assert!(
        count(&waiting["work"]["pair_checks"], "pair_checks") > 0,
        "{waiting}"
    );
    assert_eq!(waiting["work"]["pair_rejections"], json!(0), "{waiting}");
    assert_eq!(
        waiting["work"]["members"][victim_slot]["created"],
        json!(1),
        "the missing piece of the second group was not repaired: {waiting}"
    );

    // The other group's replacement directory holds its piece again.
    assert_eq!(fs::read(&victim).expect("read repaired piece"), before);
    for pair in 1..PAIRS {
        let count = slot_shards(&seeded.code, 2 * pair).len()
            + slot_shards(&seeded.code, 2 * pair + 1).len();
        assert_eq!(
            count as u64, ranges,
            "group {pair} does not hold one shard per range: {count}"
        );
    }
    for slot in [2 * held, 2 * held + 1] {
        assert_eq!(
            waiting["work"]["members"][slot]["checked"],
            json!(0),
            "the held group was probed before its return: {waiting}"
        );
        assert_eq!(
            waiting["work"]["members"][slot]["created"],
            json!(0),
            "the held group was written before its return: {waiting}"
        );
    }

    // A held group is credited only after an admitted return.
    assert_not_admitted(
        &mut client,
        json!({"op": "code_scrub_return", "group": held}),
    );
    assert_not_admitted(&mut client, json!({"op": "code_scrub_return", "group": 4}));
    assert_not_admitted(
        &mut client,
        json!({"op": "code_scrub_return", "group": (held + 1) % PAIRS}),
    );
    let still = client.ok(json!({"op": "code_scrub"}));
    assert_eq!(still["phase"], json!("waiting"), "{still}");
    assert_eq!(still["passes"], json!(0), "{still}");
    assert_eq!(still["verified_ranges"], json!(0), "{still}");
    assert_server_points(&mut client, seeded.transactions);

    // Restore the two directories and only then admit the return.
    for slot in [2 * held, 2 * held + 1] {
        fs::create_dir(slot_dir(&seeded.code, slot)).expect("recreate held slot directory");
    }
    for directory in &hidden {
        fs::remove_dir_all(directory).expect("discard the removed shards");
    }
    assert_eq!(
        client.ok(json!({"op": "code_scrub_return", "group": held})),
        json!(true),
        "the return of the restored group was not admitted"
    );
    let complete = {
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut phases: Vec<String> = Vec::new();
        loop {
            let state = client.ok(json!({"op": "code_scrub"}));
            let phase = state["phase"].as_str().unwrap_or_default().to_string();
            if phases.last() != Some(&phase) {
                phases.push(phase.clone());
            }
            if phase == "complete" {
                assert!(
                    phases.iter().any(|seen| seen == "returning"),
                    "the return phase was never reported: {phases:?}"
                );
                break state;
            }
            assert!(
                Instant::now() < deadline,
                "the returned group never completed: {state}"
            );
            thread::sleep(Duration::from_millis(5));
        }
    };
    assert_scrub_status(&complete);
    assert_eq!(complete["held_group"], json!(held), "{complete}");
    assert_eq!(complete["passes"], json!(1), "{complete}");
    assert_eq!(complete["verified_through"], json!(seeded.external_through));
    assert_eq!(complete["verified_ranges"], json!(ranges));
    assert_eq!(
        count(&complete["return_work"]["scanned_ranges"], "scanned_ranges"),
        ranges
    );
    assert_eq!(
        count(&complete["return_work"]["shard_bytes"], "shard_bytes"),
        half
    );
    assert!(
        count(&complete["return_work"]["pair_checks"], "pair_checks") > 0,
        "{complete}"
    );
    let created = complete["return_work"]["members"][2 * held]["created"]
        .as_u64()
        .unwrap_or(0)
        + complete["return_work"]["members"][2 * held + 1]["created"]
            .as_u64()
            .unwrap_or(0);
    assert_eq!(
        created, ranges,
        "the return did not rebuild one shard per range from a helper: {complete}"
    );

    // Every shard of every range is back, including the returned group.
    assert_four_shards(&seeded.code, ranges);
    assert_server_points(&mut client, seeded.transactions);
    assert_eq!(
        client.ok(json!({"op": "tier_code"}))["enabled"],
        json!(true)
    );
    stop(&mut server, &mut client);

    // A normal rebind is the only way to leave degraded service.
    let socket = temp.path().join("rebound.sock");
    let mut server = Server::start(&ServeSpec::new(&seeded.root, &socket).tier_code(
        &seeded.code,
        Some(5),
        false,
    ));
    let mut client = Client::connect(&socket).expect("connect rebound code");
    let state = client.ok(json!({"op": "tier_code"}));
    assert_eq!(state["available_mask"], json!(255), "{state}");
    assert_server_points(&mut client, seeded.transactions);
    stop(&mut server, &mut client);
}
