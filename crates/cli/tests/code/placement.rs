//! Opt-in coded placement through the operator CLI: strict admission before any
//! store open, readiness echo, inherited and default modes, and refusal to
//! switch an existing external prefix.

use std::fs;
use std::time::Duration;

use serde_json::{Value, json};

use crate::harness::*;
use crate::layout::*;
use crate::support::*;
use crate::wire::*;

fn refused(spec: &ServeSpec, label: &str) -> String {
    let failed = Server::start_expect_exit(spec, Duration::from_secs(15));
    assert_eq!(
        failed.status.code(),
        Some(1),
        "{label} was not a store error: {}",
        failed.stderr
    );
    assert!(!failed.stderr.trim().is_empty(), "{label} had no reason");
    assert!(
        fs::symlink_metadata(&spec.socket).is_err(),
        "{label} bound a socket"
    );
    failed.stderr
}

fn assert_stderr(output: &std::process::Output, needle: &str) {
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(text.contains(needle), "stderr misses {needle:?}: {text}");
}

#[test]
fn placement_flags_are_refused_before_any_store_is_opened() {
    let temp = workspace();
    let code = code_root(&temp, "code");
    let code = path_of(&code);
    let binding = temp.path().join("missing");
    let missing = path_of(&binding);
    let socket = temp.path().join("admission.sock");
    let socket_text = path_of(&socket);

    let output = run_cli(&[
        "serve",
        missing,
        "--socket",
        socket_text,
        "--code-placement",
        "digest",
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_stderr(&output, "--code-placement requires --tier-code");

    let output = run_cli(&[
        "serve",
        missing,
        "--socket",
        socket_text,
        "--tier-pool",
        code,
        "--code-placement",
        "cycle",
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_stderr(&output, "--code-placement requires --tier-code");

    let output = run_cli(&[
        "serve",
        missing,
        "--socket",
        socket_text,
        "--tier-code",
        code,
        "--code-placement",
        "wide",
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_stderr(
        &output,
        "--code-placement must be digest, cycle or balanced, got \"wide\"",
    );

    let output = run_cli(&[
        "serve",
        missing,
        "--socket",
        socket_text,
        "--tier-code",
        code,
        "--code-placement=",
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_stderr(
        &output,
        "--code-placement must be digest, cycle or balanced, got \"\"",
    );

    let output = run_cli(&[
        "serve",
        missing,
        "--socket",
        socket_text,
        "--tier-code",
        code,
        "--code-placement",
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_stderr(&output, "--code-placement requires a value");

    let output = run_cli(&[
        "serve",
        missing,
        "--socket",
        socket_text,
        "--tier-code",
        code,
        "--tier-pool",
        code,
        "--code-placement",
        "digest",
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_stderr(&output, "mutually exclusive");

    let output = run_cli(&[
        "serve",
        missing,
        "--socket",
        socket_text,
        "--tier-code",
        code,
        "--code-placement",
        "digest",
    ]);
    assert_ne!(
        output.status.code(),
        Some(2),
        "a valid placement must reach the store open: {output:?}"
    );
    assert!(!socket.exists(), "a failed serve must not bind");

    let output = run_cli(&["status", missing, "--code-placement", "digest"]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_stderr(&output, "unknown flag --code-placement");
}

#[test]
fn readiness_echoes_the_effective_placement_or_null() {
    let temp = workspace();
    let (root, _info) = init_store(&temp);
    let plain_socket = temp.path().join("plain.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &plain_socket));
    assert_eq!(
        server.ready["code_placement"],
        Value::Null,
        "a local store has no coded placement: {}",
        server.ready
    );
    let mut client = Client::connect(&plain_socket).expect("connect plain");
    stop_server(&mut server, &mut client);

    let seeded_temp = workspace();
    let seeded = seed_placed(&seeded_temp, 4, None);
    let socket = temp.path().join("default.sock");
    let mut server =
        Server::start(&ServeSpec::new(&seeded.root, &socket).tier_code(&seeded.code, None, true));
    assert_eq!(
        server.ready["code_placement"],
        json!("digest"),
        "a coded tier defaults to digest: {}",
        server.ready
    );
    assert_eq!(server.ready["tier_code"], json!(true), "{}", server.ready);
    let mut client = Client::connect(&socket).expect("connect default");
    stop_server(&mut server, &mut client);

    let status = placement_status(&seeded.root, &seeded.code);
    assert_placement_status(&status);
    assert_eq!(status["mode"], json!("digest"), "{status}");
    assert_eq!(status["durable"], json!(false), "{status}");
    assert_eq!(status["marker_bytes"], json!(0), "{status}");
}

#[test]
fn explicit_modes_are_inherited_without_the_flag_and_keep_placing() {
    let temp = workspace();
    let seeded = seed_placed(&temp, 8, Some("cycle"));
    let before = placed_objects(&seeded.code, seeded.external_ranges);
    assert_ordinals(&before, &[0, 1, 2, 3]);
    for object in &before {
        let bucket = bucket_of(&object.slots);
        assert_eq!(
            bucket,
            (object.ordinal % SLOTS as u64) as u8,
            "{}",
            object.name
        );
        let mut found = object.slots.to_vec();
        let mut expected = slots_for(&object.digest, bucket).to_vec();
        found.sort_unstable();
        expected.sort_unstable();
        assert_eq!(found, expected, "{}", object.name);
    }

    let socket = temp.path().join("inherit.sock");
    let mut server = Server::start(
        &ServeSpec::new(&seeded.root, &socket)
            .partition(2, 0, 1)
            .tier_code(&seeded.code, Some(5), false),
    );
    assert_eq!(
        server.ready["code_placement"],
        json!("cycle"),
        "the committed placement must be inherited: {}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("connect inherited");
    for index in seeded.transactions + 1..=seeded.transactions + 2 {
        let (entity, payload) = seed_document(index);
        let sequence = client.ok(commit(
            &format!("inherit-{index}"),
            vec![put_at(&entity, index as i64, &payload)],
        ))["sequence"]
            .as_u64()
            .expect("commit sequence");
        assert_eq!(sequence, index);
    }
    let head = seeded.transactions + 2;
    wait(&mut client, json!({"op": "partitions"}), |state| {
        state["through"] == json!(head)
    });
    let state = wait(&mut client, json!({"op": "tier_code"}), |state| {
        state["external_through"] == json!(head)
            && state["external_ranges"] == json!(seeded.external_ranges + 1)
    });
    assert_eq!(state["enabled"], json!(true), "{state}");
    stop_server(&mut server, &mut client);

    let after = placed_objects(&seeded.code, seeded.external_ranges + 1);
    assert_ordinals(&after, &[0, 1, 2, 3, 4]);
    for object in &after {
        let bucket = bucket_of(&object.slots);
        assert_eq!(
            bucket,
            (object.ordinal % SLOTS as u64) as u8,
            "{} after an inherited restart",
            object.name
        );
        let mut found = object.slots.to_vec();
        let mut expected = slots_for(&object.digest, bucket).to_vec();
        found.sort_unstable();
        expected.sort_unstable();
        assert_eq!(found, expected, "{}", object.name);
    }
    let status = placement_status(&seeded.root, &seeded.code);
    assert_placement_status(&status);
    assert_eq!(status["mode"], json!("cycle"), "{status}");
    assert_eq!(status["durable"], json!(true), "{status}");
    assert_eq!(status["marker_bytes"], json!(108), "{status}");
    assert_loads(&status, &after);
}

#[test]
fn explicit_digest_keeps_the_digest_rotation_without_a_marker() {
    let temp = workspace();
    let seeded = seed_placed(&temp, 8, Some("digest"));
    let objects = placed_objects(&seeded.code, seeded.external_ranges);
    assert_ordinals(&objects, &[0, 1, 2, 3]);
    for object in &objects {
        let mut found = object.slots.to_vec();
        let mut digest = digest_slots(&object.whole).to_vec();
        found.sort_unstable();
        digest.sort_unstable();
        assert_eq!(found, digest, "{} left the digest rotation", object.name);
    }
    let status = placement_status(&seeded.root, &seeded.code);
    assert_placement_status(&status);
    assert_eq!(status["mode"], json!("digest"), "{status}");
    assert_eq!(status["durable"], json!(false), "{status}");
    assert_eq!(status["marker_bytes"], json!(0), "{status}");
    assert_eq!(status["odd_ranges"], json!(0), "{status}");
    assert_eq!(status["peak_link_bytes"], json!(0), "{status}");
}

#[test]
fn balanced_buckets_take_the_least_accumulated_half_shard_bytes() {
    let temp = workspace();
    let seeded = seed_placed(&temp, 16, Some("balanced"));
    let objects = placed_objects(&seeded.code, seeded.external_ranges);
    assert_ordinals(&objects, &[0, 1, 2, 3, 4, 5, 6, 7]);

    let expected = balanced_buckets(&objects);
    for (object, bucket) in objects.iter().zip(&expected) {
        assert_eq!(
            bucket_of(&object.slots),
            *bucket,
            "{} was not placed on the least accumulated row",
            object.name
        );
        let mut found = object.slots.to_vec();
        let mut assigned = slots_for(&object.digest, *bucket).to_vec();
        found.sort_unstable();
        assigned.sort_unstable();
        assert_eq!(found, assigned, "{} role slots", object.name);
    }

    let status = placement_status(&seeded.root, &seeded.code);
    assert_placement_status(&status);
    assert_eq!(status["mode"], json!("balanced"), "{status}");
    assert_eq!(status["durable"], json!(true), "{status}");
    assert_eq!(status["marker_bytes"], json!(108), "{status}");
    assert_loads(&status, &objects);
}

#[test]
fn an_existing_prefix_refuses_a_different_mode() {
    let temp = workspace();
    let balanced = seed_placed(&temp, 4, Some("balanced"));

    for label in ["digest", "cycle"] {
        let socket = temp.path().join(format!("switch-{label}.sock"));
        let mut spec = placement_spec(&balanced.root, &socket, &balanced.code);
        spec.extra.push("--code-placement".into());
        spec.extra.push(label.into());
        refused(&spec, label);
    }

    let same = temp.path().join("same.sock");
    let mut server = Server::start(&placement_spec(&balanced.root, &same, &balanced.code));
    assert_eq!(
        server.ready["code_placement"],
        json!("balanced"),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&same).expect("connect same mode");
    stop_server(&mut server, &mut client);

    let digest_temp = workspace();
    let digest = seed_placed(&digest_temp, 4, None);
    let socket = digest_temp.path().join("digest-switch.sock");
    let mut spec = placement_spec(&digest.root, &socket, &digest.code);
    spec.extra.push("--code-placement".into());
    spec.extra.push("cycle".into());
    refused(&spec, "cycle over digest");
}
