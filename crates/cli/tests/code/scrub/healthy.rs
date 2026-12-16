//! A healthy automatic scrub: real missing shards are rebuilt from verified
//! bytes, the sweep repeats, and a running sweep keeps the prefix it started
//! from while later sealed ranges wait for the next one.

use std::fs;

use serde_json::{Value, json};

use crate::harness::*;
use crate::shards::assert_four_shards;
use crate::support::*;
use crate::wire::{Client, commit, put_at};

use super::support::{assert_scrub_status, count, half_shard_bytes, stop, wait_scrub, with_scrub};

struct Removed {
    slot: usize,
    name: std::ffi::OsString,
    bytes: Vec<u8>,
}

fn remove_one_shard(code: &std::path::Path, slot: usize) -> Removed {
    let file = slot_shards(code, slot)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("slot-{slot} holds no shard"));
    let removed = Removed {
        slot,
        name: file.file_name().expect("shard name").to_owned(),
        bytes: fs::read(&file).expect("read the shard to remove"),
    };
    fs::remove_file(&file).expect("remove one shard");
    removed
}

#[test]
fn a_healthy_scrub_repairs_missing_pieces_and_repeats_sweeps() {
    let temp = workspace();
    let seeded = seed_code(&temp, 8);
    let ranges = seeded.external_ranges;
    assert!(ranges >= 2, "the fixture needs sealed ranges");
    let half = half_shard_bytes(&seeded.code);
    assert!(half > 0, "the fixture needs shard bytes");

    let slots = nonempty_slots(&seeded.code);
    let first = slots[0];
    let second = *slots
        .iter()
        .find(|slot| **slot / 2 != first / 2)
        .expect("a second group");
    let removed: Vec<Removed> = [first, second]
        .into_iter()
        .map(|slot| remove_one_shard(&seeded.code, slot))
        .collect();
    assert_eq!(shard_files(&seeded.code).len() as u64, 4 * ranges - 2);

    let socket = temp.path().join("healthy-scrub.sock");
    let mut server = Server::start(&with_scrub(
        ServeSpec::new(&seeded.root, &socket).tier_code(&seeded.code, None, false),
        25,
    ));
    assert_eq!(server.ready["code_scrub_ms"], json!(25), "{}", server.ready);
    let mut client = Client::connect(&socket).expect("connect healthy scrub");
    let state = wait_scrub(&mut client, |state| {
        state["passes"].as_u64().unwrap_or(0) >= 2
            && state["verified_through"] == json!(seeded.external_through)
            && state["verified_ranges"] == json!(ranges)
    });
    assert_scrub_status(&state);
    assert_eq!(state["interval_ms"], json!(25), "{state}");
    assert_eq!(state["held_group"], Value::Null, "{state}");
    assert_eq!(
        state["target_through"],
        json!(seeded.external_through),
        "{state}"
    );
    assert_eq!(state["target_ranges"], json!(ranges), "{state}");
    assert!(
        ["idle", "scanning", "returning"].contains(&state["phase"].as_str().unwrap_or_default()),
        "a healthy scrub settles in idle, scanning or returning: {state}"
    );
    let passes = count(&state["passes"], "passes");
    let scanned = count(&state["work"]["scanned_ranges"], "scanned_ranges");
    let shard_bytes = count(&state["work"]["shard_bytes"], "shard_bytes");
    assert!(
        (passes * ranges..=(passes + 1) * ranges).contains(&scanned),
        "scanned ranges disagree with {passes} sweeps of {ranges}: {state}"
    );
    assert!(
        (passes * half..=(passes + 1) * half).contains(&shard_bytes),
        "shard bytes disagree with {passes} sweeps of {half}: {state}"
    );
    assert!(
        count(&state["work"]["pair_checks"], "pair_checks") > 0,
        "{state}"
    );
    assert_eq!(state["work"]["pair_rejections"], json!(0), "{state}");

    for piece in &removed {
        assert_eq!(
            state["work"]["members"][piece.slot]["created"],
            json!(1),
            "the missing piece at slot-{} was not repaired: {state}",
            piece.slot
        );
        let repaired = slot_shards(&seeded.code, piece.slot)
            .into_iter()
            .find(|file| file.file_name() == Some(piece.name.as_os_str()))
            .unwrap_or_else(|| panic!("the scrub did not recreate slot-{}'s shard", piece.slot));
        assert_eq!(
            fs::read(&repaired).expect("read repaired shard"),
            piece.bytes,
            "the repaired shard is not the verified original"
        );
    }
    assert_four_shards(&seeded.code, ranges);
    assert_server_points(&mut client, seeded.transactions);
    stop(&mut server, &mut client);
}

#[test]
fn a_sweep_pins_its_prefix_and_repeats_after_sealed_growth() {
    let temp = workspace();
    let seeded = seed_code(&temp, 8);
    let start_through = seeded.external_through;
    let start_ranges = seeded.external_ranges;
    assert!(start_ranges >= 2, "the fixture needs sealed ranges");

    let socket = temp.path().join("growth-scrub.sock");
    let mut server = Server::start(&with_scrub(
        ServeSpec::new(&seeded.root, &socket)
            .partition(2, 0, 1)
            .tier_code(&seeded.code, Some(5), false),
        300,
    ));
    let mut client = Client::connect(&socket).expect("connect growing scrub");
    let first = client.ok(json!({"op": "code_scrub"}));
    assert_scrub_status(&first);
    assert_eq!(first["target_through"], json!(start_through), "{first}");
    assert_eq!(first["target_ranges"], json!(start_ranges), "{first}");
    assert_eq!(first["verified_ranges"], json!(0), "{first}");

    let head = seeded.transactions + 4;
    for index in seeded.transactions + 1..=head {
        let (entity, payload) = seed_document(index);
        let sequence = client.ok(commit(
            &format!("scrub-growth-{index}"),
            vec![put_at(&entity, index as i64, &payload)],
        ))["sequence"]
            .as_u64()
            .expect("commit sequence");
        assert_eq!(sequence, index);
    }
    wait(&mut client, json!({"op": "tier_code"}), |state| {
        state["external_through"] == json!(head)
    });

    let mid = client.ok(json!({"op": "code_scrub"}));
    assert_scrub_status(&mid);
    assert_eq!(mid["external_through"], json!(head), "{mid}");
    assert_eq!(
        mid["target_through"],
        json!(start_through),
        "the running sweep must keep the prefix it started from: {mid}"
    );
    assert!(
        count(&mid["through"], "through") < count(&mid["target_through"], "target_through"),
        "the first sweep should still be in flight: {mid}"
    );

    let grown_ranges = mid["external_ranges"].as_u64().expect("external ranges");
    assert!(
        grown_ranges > start_ranges,
        "no new range was sealed: {mid}"
    );
    let settled = wait_scrub(&mut client, |state| {
        state["verified_through"] == json!(head) && state["passes"].as_u64().unwrap_or(0) >= 2
    });
    assert_scrub_status(&settled);
    assert_eq!(settled["target_through"], json!(head), "{settled}");
    assert_eq!(settled["target_ranges"], json!(grown_ranges), "{settled}");
    assert_eq!(settled["verified_ranges"], json!(grown_ranges), "{settled}");
    assert!(
        count(&settled["work"]["scanned_ranges"], "scanned_ranges") >= start_ranges + grown_ranges,
        "the repeated sweeps did not cover both prefixes: {settled}"
    );
    assert_server_points(&mut client, head);
    stop(&mut server, &mut client);
}

#[test]
fn an_empty_coded_prefix_reports_idle() {
    let temp = workspace();
    let (root, _info) = init_store(&temp);
    let code = code_root(&temp, "idle-code");
    let socket = temp.path().join("idle-scrub.sock");
    let mut server = Server::start(&with_scrub(
        ServeSpec::new(&root, &socket).tier_code(&code, None, false),
        25,
    ));
    assert_eq!(server.ready["code_scrub_ms"], json!(25), "{}", server.ready);
    let mut client = Client::connect(&socket).expect("connect empty scrub");
    let state = client.ok(json!({"op": "code_scrub"}));
    assert_scrub_status(&state);
    assert_eq!(state["phase"], json!("idle"), "{state}");
    assert_eq!(state["interval_ms"], json!(25), "{state}");
    assert_eq!(state["external_ranges"], json!(0), "{state}");
    assert_eq!(state["verified_ranges"], json!(0), "{state}");
    assert_eq!(state["passes"], json!(0), "{state}");
    stop(&mut server, &mut client);
}
