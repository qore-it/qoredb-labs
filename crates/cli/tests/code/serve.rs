//! A code-attached service: paused-readiness echo, attachment refusals, healthy
//! restart with new sealed ranges, and a self-contained backup.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde_json::json;

use crate::harness::*;
use crate::shards::*;
use crate::support::*;
use crate::wire::*;

fn stop(server: &mut Server, client: &mut Client) {
    assert!(graceful_shutdown(client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

#[test]
fn serve_refuses_a_code_pool_beside_a_mirror_or_a_second_attachment() {
    let temp = workspace();
    let (root, _info) = init_store(&temp);
    let code = code_root(&temp, "code");
    let mirror = temp.path().join("mirror");
    fs::create_dir(&mirror).expect("mirror directory");

    let socket = temp.path().join("mirror.sock");
    let refused = Server::start_expect_exit(
        &ServeSpec::new(&root, &socket)
            .tier_code(&code, None, true)
            .mirror(&mirror, None, None),
        Duration::from_secs(15),
    );
    assert_eq!(refused.status.code(), Some(2), "{}", refused.stderr);
    assert!(
        refused
            .stderr
            .contains("--mirror-dir cannot be combined with --tier-code"),
        "mirror refusal named something else: {}",
        refused.stderr
    );
    assert!(!socket.exists(), "a refused serve must not bind");

    let socket = temp.path().join("twice.sock");
    let output = run_cli(&[
        "serve",
        path_of(&root),
        "--socket",
        path_of(&socket),
        "--tier-code",
        path_of(&code),
        "--tier-pool",
        path_of(&code),
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("mutually exclusive"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!socket.exists(), "a refused serve must not bind");
}

#[test]
fn code_serve_echoes_the_whole_range_read_mode() {
    let temp = workspace();
    let seeded = seed_code(&temp, 4);
    let socket = temp.path().join("whole.sock");
    let mut server = Server::start(
        &ServeSpec::new(&seeded.root, &socket)
            .tier_code(&seeded.code, None, true)
            .tier_read("whole"),
    );
    assert_eq!(
        server.ready["tier_read"],
        json!("whole"),
        "{}",
        server.ready
    );
    assert_eq!(server.ready["tier_code"], json!(true), "{}", server.ready);
    let mut client = Client::connect(&socket).expect("connect whole read");
    let cut = client.ok(json!({"op": "pin", "branch": "main"}));
    let point = client.ok(json!({
        "op": "point",
        "cut": cut,
        "entity": "code-doc-2",
        "selector": "latest",
    }));
    assert_eq!(
        point["operation"]["payload"],
        json!("code document 2"),
        "{point}"
    );
    stop(&mut server, &mut client);
}

#[test]
fn a_code_store_is_not_a_strict_tier_directory() {
    let temp = workspace();
    let seeded = seed_code(&temp, 4);
    let output = run_cli(&[
        "status",
        path_of(&seeded.root),
        "--tier",
        "--tier-dir",
        path_of(&seeded.code),
    ]);
    assert!(
        !output.status.success(),
        "the strict single directory must not accept a code root: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    let output = run_cli(&[
        "status",
        path_of(&seeded.root),
        "--tier",
        "--tier-code",
        path_of(&seeded.code),
        "--tier-pool",
        path_of(&seeded.code),
    ]);
    assert_eq!(
        output.status.code(),
        Some(2),
        "attachments must be exclusive: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn a_restarted_server_serves_and_keeps_sealing_into_the_code_pool() {
    let temp = workspace();
    let seeded = seed_code(&temp, 6);
    let before = fingerprint(&seeded.code);

    let socket = temp.path().join("restart.sock");
    let mut server = Server::start(
        &ServeSpec::new(&seeded.root, &socket)
            .partition(2, 0, 1)
            .tier_code(&seeded.code, Some(5), false),
    );
    assert_eq!(server.ready["tier_code"], json!(true), "{}", server.ready);
    let mut client = Client::connect(&socket).expect("connect restarted code");
    for (entity, payload) in expected_payloads(seeded.transactions) {
        let cut = client.ok(json!({"op": "pin", "branch": "main"}));
        let point = client.ok(json!({
            "op": "point",
            "cut": cut,
            "entity": entity,
            "selector": "latest",
        }));
        assert_eq!(
            point["operation"]["payload"],
            json!(payload),
            "restart read of {entity} disagreed: {point}"
        );
    }
    let mut last = None;
    for index in seeded.transactions + 1..=seeded.transactions + 2 {
        let (entity, payload) = seed_document(index);
        let sequence = client.ok(commit(
            &format!("code-restart-{index}"),
            vec![put_at(&entity, index as i64, &payload)],
        ))["sequence"]
            .as_u64()
            .expect("commit sequence");
        assert_eq!(sequence, index);
        last = Some((entity, payload));
    }
    let head = seeded.transactions + 2;
    wait(&mut client, json!({"op": "partitions"}), |state| {
        state["through"] == json!(head)
    });
    let state = wait(&mut client, json!({"op": "tier_code"}), |state| {
        state["external_through"] == json!(head)
    });
    assert_code_status(&state);
    assert_eq!(state["available_mask"], json!(255), "{state}");
    stop(&mut server, &mut client);

    let after = fingerprint(&seeded.code);
    assert_ne!(before, after, "the new range did not reach the code pool");
    let ranges = state["external_ranges"].as_u64().expect("ranges");
    assert_four_shards(&seeded.code, ranges);
    let (entity, payload) = last.expect("two commits were written");
    let document = code_cli("point", &seeded.root, &seeded.code, &[&entity]);
    assert_eq!(
        document["operation"]["payload"],
        json!(payload),
        "{document}"
    );
}

fn describe(code: &Path) -> Vec<(String, u64)> {
    shard_files(code)
        .into_iter()
        .map(|file| {
            let name = file
                .strip_prefix(code)
                .unwrap_or(&file)
                .to_string_lossy()
                .into_owned();
            let length = fs::metadata(&file).expect("stat shard").len();
            (name, length)
        })
        .collect()
}

#[test]
fn backup_code_is_self_contained_and_restores_without_the_pool() {
    let temp = workspace();
    let seeded = seed_code(&temp, 4);
    let before = describe(&seeded.code);

    let package = temp.path().join("package");
    let report = code_cli("backup", &seeded.root, &seeded.code, &[path_of(&package)]);
    assert!(report.is_object(), "{report}");
    assert_eq!(
        describe(&seeded.code),
        before,
        "backup mutated the code pool"
    );

    let verified = cli(&["verify", path_of(&package)]);
    assert!(verified.is_object(), "{verified}");
    let restored = temp.path().join("restored");
    let restored_report = cli(&["restore", path_of(&package), path_of(&restored)]);
    assert!(restored_report.is_object(), "{restored_report}");
    let info = cli(&["status", path_of(&restored)]);
    assert_eq!(info["head"], json!(4), "{info}");
    let document = cli(&["point", path_of(&restored), "code-doc-1"]);
    assert_eq!(
        document["operation"]["payload"],
        json!("code document 1"),
        "{document}"
    );
}
