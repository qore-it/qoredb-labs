//! Mask modes on an empty or pre-sealed coded store: the first transfer's
//! durable marker, cold whole and frame reads over an installed prefix, and the
//! help contracts that keep the older modes unchanged.

use serde_json::{Value, json};

use crate::harness::*;
use crate::layout::*;
use crate::shards::expected_slots;
use crate::support::*;
use crate::window_support::*;
use crate::wire::*;

#[test]
fn an_empty_store_reports_the_mask_mode_without_a_marker() {
    let temp = workspace();
    let (root, _info) = init_store(&temp);
    let code = code_root(&temp, "empty-code");
    let socket = temp.path().join("empty.sock");
    let spec = ServeSpec::new(&root, &socket)
        .partition(2, 0, 1)
        .tier_code(&code, Some(5), false)
        .placement("online");
    let mut server = Server::start(&spec);
    assert_eq!(
        server.ready["code_placement"],
        json!("online"),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("connect empty mask store");

    let placement = client.ok(json!({"op": "code_placement"}));
    assert_placement_status(&placement);
    assert_eq!(placement["mode"], json!("online"), "{placement}");
    assert_eq!(placement["durable"], json!(false), "{placement}");
    assert_eq!(placement["marker_bytes"], json!(0), "{placement}");
    assert_eq!(placement["mask_bytes"], json!(ZERO_MASKS), "{placement}");

    let cold = client.ok(json!({"op": "code_window"}));
    assert_window(&cold);
    assert_eq!(cold["limit"], json!(1), "{cold}");
    assert_eq!(cold["decisions"], json!(0), "{cold}");
    assert_eq!(cold["visible_ranges"], json!(0), "{cold}");
    assert_eq!(cold["last_mask"], Value::Null, "{cold}");
    assert_eq!(cold["last_visible"], json!(0), "{cold}");

    for index in 1..=2 {
        let (entity, payload) = seed_document(index);
        let sequence = client.ok(commit(
            &format!("empty-{index}"),
            vec![put_at(&entity, index as i64, &payload)],
        ))["sequence"]
            .as_u64()
            .expect("commit sequence");
        assert_eq!(sequence, index);
    }
    wait(&mut client, json!({"op": "partitions"}), |state| {
        state["through"] == json!(2)
    });
    wait(&mut client, json!({"op": "tier_code"}), |state| {
        state["external_through"] == json!(2) && state["external_ranges"] == json!(1)
    });
    let objects = placed_objects(&code, 1);
    let window = client.ok(json!({"op": "code_window"}));
    assert_window(&window);
    assert_eq!(
        window["decisions"],
        json!(1),
        "the first committed range was not decided: {window}"
    );
    assert_eq!(window["visible_ranges"], json!(1), "{window}");
    assert_eq!(window["last_visible"], json!(1), "{window}");
    assert_eq!(
        window["last_mask"],
        json!(mask_of(&objects[0].slots)),
        "{window}"
    );
    stop_server(&mut server, &mut client);

    let status = placement_status(&root, &code);
    assert_placement_status(&status);
    assert_eq!(status["mode"], json!("online"), "{status}");
    assert_eq!(status["durable"], json!(true), "{status}");
    assert_eq!(status["marker_bytes"], json!(MASK_MARKER_BYTES), "{status}");
    assert_mask_placement(&status, &objects);
}

#[test]
fn whole_and_frame_reads_serve_a_pre_sealed_mask_history() {
    let temp = workspace();
    let seeded = seed_placed(&temp, 8, Some("window"));
    let before = fingerprint(&seeded.code);
    for read in ["whole", "frame"] {
        let socket = temp.path().join(format!("read-{read}.sock"));
        let spec = placement_spec(&seeded.root, &socket, &seeded.code)
            .partition(2, 0, 1)
            .tier_read(read);
        let mut server = Server::start(&spec);
        assert_eq!(
            server.ready["code_placement"],
            json!("window"),
            "{}",
            server.ready
        );
        assert_eq!(server.ready["tier_read"], json!(read), "{}", server.ready);
        let mut client = Client::connect(&socket).expect("connect reader");
        assert_server_points(&mut client, seeded.transactions);
        let window = client.ok(json!({"op": "code_window"}));
        assert_window(&window);
        assert_eq!(window["limit"], json!(9), "{window}");
        assert_eq!(
            window["decisions"],
            json!(0),
            "a bind over a pre-sealed prefix decided: {window}"
        );
        assert_eq!(window["visible_ranges"], json!(0), "{window}");
        assert_eq!(window["preview_ranges"], json!(0), "{window}");
        assert_eq!(window["preview_bytes"], json!(0), "{window}");
        assert_eq!(window["last_mask"], Value::Null, "{window}");
        assert_eq!(window["last_visible"], json!(0), "{window}");
        stop_server(&mut server, &mut client);

        let status = placement_status(&seeded.root, &seeded.code);
        assert_placement_status(&status);
        assert_eq!(status["mode"], json!("window"), "{status}");
    }
    assert_eq!(
        fingerprint(&seeded.code),
        before,
        "reads moved the coded placement"
    );
}

#[test]
fn a_mask_backup_is_self_contained_and_resets_the_placement() {
    let temp = workspace();
    let seeded = seed_placed(&temp, 6, Some("window"));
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
        "a restored local store has no mask placement: {}",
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
        "restore must reset the mask placement: {}",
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
    assert!(
        status.get("mask_bytes").is_none(),
        "digest must not report a mask census: {status}"
    );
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
fn help_documents_the_mask_modes_and_keeps_older_contracts() {
    let serve = String::from_utf8(run_cli(&["help", "serve"]).stdout).expect("serve help");
    for needle in [
        "--code-placement digest|cycle|balanced|online|window",
        "108-byte durable marker",
        "Older operators cannot open that store",
        "172-byte durable marker",
        "cannot switch",
        "online:",
        "window:",
        "requires --tier-code",
    ] {
        assert!(serve.contains(needle), "serve help misses {needle}");
    }

    let status = String::from_utf8(run_cli(&["help", "status"]).stdout).expect("status help");
    for needle in ["--code-layout", "mask_bytes", "172"] {
        assert!(status.contains(needle), "status help misses {needle}");
    }

    let request = String::from_utf8(run_cli(&["help", "request"]).stdout).expect("request help");
    for needle in ["code_window", "last_mask", "preview_bytes", "limit"] {
        assert!(request.contains(needle), "request help misses {needle}");
    }

    let global = String::from_utf8(run_cli(&["help"]).stdout).expect("global help");
    for needle in [
        "digest|cycle|balanced|online|window",
        "172-byte",
        "code_window",
        "mask_bytes",
    ] {
        assert!(global.contains(needle), "global help misses {needle}");
    }
}
