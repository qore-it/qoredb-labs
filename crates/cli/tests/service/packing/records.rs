//! Packing under a live policy: independent and temporal sealed records, the
//! report charges, and reads after the policy is switched off.

use super::*;

#[test]
fn independent_packing_compresses_repeated_records_and_reopens_off() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("independent.sock");
    let spec = partition_spec(&root, &socket, Some("independent"));
    let mut server = Server::start(&spec);
    assert_ready_mode(&server.ready, "independent");

    let mut client = Client::connect(&socket).expect("connect");
    let mut expected: BTreeMap<String, String> = BTreeMap::new();
    let base: Vec<String> = (0..8u64).map(|slot| entropy(500 + slot, 320)).collect();
    for tx in 1..=8u64 {
        let mut mutations = Vec::new();
        for slot in 0..8u64 {
            let payload = if tx == 1 {
                base[slot as usize].clone()
            } else {
                tweak(&base[slot as usize], tx * 37 + slot)
            };
            let entity = format!("doc-{slot}");
            expected.insert(entity.clone(), payload.clone());
            mutations.push(put_at(&entity, (tx * 100 + slot) as i64, &payload));
        }
        assert_eq!(
            client.ok(commit(&format!("ind-{tx}"), mutations))["sequence"],
            json!(tx)
        );
    }
    wait_partitions(&mut client, 8);
    let report = wait_packing(&mut client, 8, "independent", false);
    assert_packing_report(&report, "independent");
    assert_eq!(report["packed_layout"], json!(true), "{report}");
    assert_eq!(report["temporal"], json!(0), "{report}");
    assert_classification(&report);
    assert!(
        report["independent"].as_u64().unwrap_or(0) >= 1,
        "repeated records must be packed independently: {report}"
    );
    assert!(report["saved_bytes"].as_u64().unwrap_or(0) >= 1, "{report}");

    let compaction = client.ok(json!({"op": "compaction"}));
    assert_eq!(compaction["enabled"], json!(true), "{compaction}");
    assert_eq!(compaction["compact_layout"], json!(true), "{compaction}");
    assert_live_reads(&mut client, &expected);
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    assert_cli_reads(&root, &expected, "independent read");

    let mut server = Server::start(&spec);
    assert_ready_mode(&server.ready, "independent");
    let mut client = Client::connect(&socket).expect("reconnect");
    let reopened = client.ok(json!({"op": "packing"}));
    assert_packing_report(&reopened, "independent");
    assert_eq!(reopened["packed_layout"], json!(true), "{reopened}");
    assert_eq!(reopened["through"], json!(8), "{reopened}");
    assert_counters_zero(&reopened);
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());

    // An operator without the flag keeps reading the durable marker.
    let plain_socket = temp.path().join("independent-plain.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &plain_socket));
    assert_ready_mode(&server.ready, "off");
    let mut client = Client::connect(&plain_socket).expect("connect plain");
    let off = client.ok(json!({"op": "packing"}));
    assert_packing_report(&off, "off");
    assert_eq!(off["packed_layout"], json!(true), "{off}");
    assert_counters_zero(&off);
    assert_eq!(
        client.ok(json!({"op": "compaction"}))["compact_layout"],
        json!(true)
    );
    assert_live_reads(&mut client, &expected);
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

#[test]
fn temporal_packing_references_one_predecessor_and_keeps_history_readable() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("temporal.sock");
    let spec = partition_spec(&root, &socket, Some("temporal"));
    let mut server = Server::start(&spec);
    assert_ready_mode(&server.ready, "temporal");

    let mut client = Client::connect(&socket).expect("connect");
    let base = entropy(7_777, 320);
    let mut latest = base.clone();
    for tx in 1..=8u64 {
        if tx > 1 {
            latest = tweak(&base, tx * 53);
        }
        assert_eq!(
            client.ok(commit(
                &format!("temp-{tx}"),
                vec![put_at("doc", (tx * 10) as i64, &latest)],
            ))["sequence"],
            json!(tx)
        );
    }
    wait_partitions(&mut client, 8);
    let report = wait_packing(&mut client, 8, "temporal", true);
    assert_packing_report(&report, "temporal");
    let temporal = report["temporal"].as_u64().expect("temporal");
    assert!(temporal >= 1, "{report}");
    let anchors = report["anchor_bytes"].as_u64().expect("anchor");
    assert!(
        anchors >= 1,
        "temporal records reference stored anchors: {report}"
    );
    assert!(
        anchors <= temporal * 32_768,
        "each anchor is one stored record of at most 32768 canonical bytes: {report}"
    );
    assert_classification(&report);
    assert!(
        report["saved_bytes"].as_u64().unwrap_or(0) >= temporal * 64,
        "each reference clears the 64-byte further-saving floor: {report}"
    );

    // Irregular history after the sealed reference run stays readable.
    let flip = entropy(31_337, 200);
    for (tx, mutation) in [
        (9u64, put_at("flip", 900, &flip)),
        (
            10,
            json!({"entity": "flip", "operation": {"kind": "delete", "reason": "gap"}}),
        ),
        (
            11,
            json!({"entity": "flip", "operation": {"kind": "restore", "payload": flip.clone()}}),
        ),
        (12, put_at("flip", 1200, &flip)),
    ] {
        assert_eq!(
            client.ok(commit(&format!("irregular-{tx}"), vec![mutation]))["sequence"],
            json!(tx)
        );
    }
    wait_partitions(&mut client, 12);
    let settled = wait_packing(&mut client, 12, "temporal", true);
    assert_classification(&settled);
    assert_eq!(live_payload(&mut client, "doc"), json!(latest));
    assert_eq!(live_payload(&mut client, "flip"), json!(flip));
    let partitions = client.ok(json!({"op": "partitions"}));
    assert_eq!(partitions["through"], json!(12), "{partitions}");
    assert_eq!(
        client.ok(json!({"op": "compaction"}))["compact_layout"],
        json!(true)
    );
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    assert_eq!(point_payload(&root, "doc", "temporal read"), json!(latest));
    assert_eq!(
        point_payload(&root, "flip", "temporal irregular read"),
        json!(flip)
    );

    // Policy off on the same durable marker still decodes both records.
    let off_socket = temp.path().join("temporal-off.sock");
    let mut server = Server::start(&partition_spec(&root, &off_socket, None));
    assert_ready_mode(&server.ready, "off");
    let mut client = Client::connect(&off_socket).expect("connect off");
    let off = client.ok(json!({"op": "packing"}));
    assert_packing_report(&off, "off");
    assert_eq!(off["through"], json!(12), "{off}");
    assert_eq!(off["packed_layout"], json!(true), "{off}");
    assert_counters_zero(&off);
    assert_eq!(live_payload(&mut client, "doc"), json!(latest));
    let pin = client.ok(json!({"op": "pin", "branch": "main"}));
    let history = client.ok(json!({
        "op": "history",
        "cut": pin,
        "entity": "doc",
        "after": 0,
        "limits": {"rows": 32, "bytes": 1048576, "examined": 256},
    }));
    let rows = history["items"].as_array().expect("history items");
    assert_eq!(rows.len(), 8, "full replay keeps every version: {history}");
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());

    // An operator without either flag keeps reading the durable marker.
    let plain_socket = temp.path().join("temporal-plain.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &plain_socket));
    assert_ready_mode(&server.ready, "off");
    let mut client = Client::connect(&plain_socket).expect("connect plain");
    assert_eq!(live_payload(&mut client, "doc"), json!(latest));
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());

    let package = temp.path().join("packed-backup");
    let restored = temp.path().join("packed-restored");
    for (op, source, destination) in [
        ("backup", &root, &package),
        ("restore", &package, &restored),
    ] {
        let output = run_cli(&[
            op,
            source.to_str().expect("utf-8 source"),
            destination.to_str().expect("utf-8 destination"),
        ]);
        assert_success(&output, op);
    }
    assert_eq!(
        point_payload(&restored, "doc", "restored temporal read"),
        json!(latest)
    );
}
