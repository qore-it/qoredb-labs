//! Active grouped extent layouts: a requested width before any transfer, real
//! `.qex` census accounting, an inherited width after a restart, whole, frame
//! and auto reads over one grouped prefix, and two different widths.

use std::time::Duration;

use serde_json::{Value, json};

use crate::extent_support::*;
use crate::harness::*;
use crate::support::*;
use crate::wire::{Client, graceful_shutdown};

fn stop(server: &mut Server, client: &mut Client) {
    assert!(graceful_shutdown(client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

/// Reads one payload per listed document index through the bound server.
fn read_documents(client: &mut Client, indexes: &[u64]) {
    for index in indexes {
        let (entity, payload) = seed_document(*index);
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
            "grouped read of {entity} disagreed: {point}"
        );
    }
}

#[test]
fn a_requested_width_is_reported_before_the_first_transfer() {
    let temp = workspace();
    let (root, _info) = init_store(&temp);
    let code = code_root(&temp, "pending-code");
    let socket = temp.path().join("pending.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .tier_code(&code, None, false)
            .extents(4),
    );
    assert_eq!(
        server.ready["code_extent_ranges"],
        json!(4),
        "a requested width is echoed: {}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("connect pending extents");
    let state = extents_of(&mut client);
    assert_extent_status(&state);
    assert_eq!(state["width"], json!(4), "{state}");
    assert_eq!(state["durable"], json!(false), "{state}");
    assert_eq!(state["external_ranges"], json!(0), "{state}");
    assert_eq!(state["coded_bytes"], json!(0), "{state}");
    stop(&mut server, &mut client);

    let reopened = extent_status(&root, &code);
    assert_extent_status(&reopened);
    assert_eq!(
        reopened["width"],
        json!(0),
        "an unused request commits nothing: {reopened}"
    );
    assert_eq!(reopened["durable"], json!(false), "{reopened}");
}

#[test]
fn a_grouped_prefix_transfers_its_census_and_inherits_its_width() {
    let temp = workspace();
    let grouped = seed_grouped(&temp, 16, 4);
    assert_eq!(grouped.ranges, 8, "two rows per sealed range");
    assert_eq!(
        grouped.workers["transfers"], grouped.extents["extents"],
        "one transfer per installed group: {}",
        grouped.workers
    );

    let socket = temp.path().join("inherit.sock");
    let mut server = Server::start(&ServeSpec::new(&grouped.root, &socket).tier_code(
        &grouped.code,
        None,
        false,
    ));
    assert_eq!(
        server.ready["code_extent_ranges"],
        json!(4),
        "an omitted width inherits the committed one: {}",
        server.ready
    );
    assert!(
        server.ready.get("code_scrub_ms").is_none(),
        "an unrequested scrub stays absent: {}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("connect inherited extents");
    let state = extents_of(&mut client);
    assert_extent_status(&state);
    assert_eq!(state["width"], json!(4), "{state}");
    assert_eq!(state["durable"], json!(true), "{state}");
    assert_eq!(state["external_ranges"], json!(grouped.ranges), "{state}");
    assert_eq!(state["extents"], json!(2), "{state}");
    assert_eq!(
        state["reference_bytes"],
        json!(grouped.ranges * REFERENCE_BYTES),
        "{state}"
    );
    assert_qex_matches(&grouped.code, &state);
    assert!(
        conventional_files(&grouped.code).is_empty(),
        "a grouped prefix kept conventional shards"
    );

    let workers = workers_of(&mut client);
    assert_workers(&workers);
    assert_eq!(workers["scrub_batch"], json!(0), "{workers}");
    assert_eq!(workers["scrub_lanes"], json!(0), "{workers}");
    assert_eq!(
        workers["transfers"],
        json!(0),
        "a completed prefix installs nothing: {workers}"
    );
    assert_eq!(workers["head"], state["head"], "{workers}");

    read_documents(&mut client, &[1, 5, 16]);
    stop(&mut server, &mut client);

    let report = extent_status(&grouped.root, &grouped.code);
    assert_extent_status(&report);
    assert_eq!(report, state, "status --extent-layout left the op report");
    assert_qex_matches(&grouped.code, &report);
}

#[test]
fn whole_frame_and_auto_reads_serve_one_grouped_prefix() {
    let temp = workspace();
    let grouped = seed_grouped(&temp, 8, 2);
    let sparse = [1, 3, 5, 7];

    let socket = temp.path().join("whole-grouped.sock");
    let mut server = Server::start(
        &ServeSpec::new(&grouped.root, &socket)
            .tier_code(&grouped.code, None, false)
            .tier_read("whole"),
    );
    assert_eq!(
        server.ready["code_extent_ranges"],
        json!(2),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("connect whole grouped");
    read_documents(&mut client, &sparse);
    let proofs: Value = client.ok(json!({"op": "tier_proofs"}));
    assert_eq!(
        proofs["frame_reads"],
        json!(0),
        "whole reads stay whole: {proofs}"
    );
    stop(&mut server, &mut client);

    let socket = temp.path().join("frame-grouped.sock");
    let mut server = Server::start(
        &ServeSpec::new(&grouped.root, &socket)
            .tier_code(&grouped.code, None, false)
            .tier_read("frame"),
    );
    let mut client = Client::connect(&socket).expect("connect frame grouped");
    read_documents(&mut client, &sparse);
    let proofs: Value = client.ok(json!({"op": "tier_proofs"}));
    let external = extents_of(&mut client)["external_bytes"]
        .as_u64()
        .expect("external bytes");
    let frames = proofs["frame_reads"].as_u64().unwrap_or(0);
    assert!(
        frames >= sparse.len() as u64,
        "a grouped transfer must carry a proof per range: {proofs}"
    );
    assert!(
        proofs["frame_bytes"].as_u64().unwrap_or(u64::MAX) < external,
        "half the frames must cost less than the whole prefix: {proofs}"
    );
    stop(&mut server, &mut client);

    let socket = temp.path().join("auto-grouped.sock");
    let mut server = Server::start(
        &ServeSpec::new(&grouped.root, &socket)
            .tier_code(&grouped.code, None, false)
            .tier_read("auto"),
    );
    let mut client = Client::connect(&socket).expect("connect auto grouped");
    read_documents(&mut client, &sparse);
    let proofs: Value = client.ok(json!({"op": "tier_proofs"}));
    assert!(
        proofs["catalog_lookups"].as_u64().unwrap_or(0) >= sparse.len() as u64,
        "auto must reuse the durable grouped proof, not miss: {proofs}"
    );
    assert_eq!(
        proofs["cache_lookups"],
        json!(0),
        "a durable proof needs no transient record: {proofs}"
    );
    stop(&mut server, &mut client);
}

#[test]
fn a_grouped_layout_combines_with_a_committed_placement() {
    let temp = workspace();
    let grouped = seed_grouped_as(&temp, 8, 4, Some("cycle"));
    assert_eq!(grouped.ranges, 4, "two rows per sealed range");
    assert_eq!(
        grouped.workers["transfers"], grouped.extents["extents"],
        "one transfer per installed group: {}",
        grouped.workers
    );

    let socket = temp.path().join("cycle-grouped.sock");
    let mut server = Server::start(&ServeSpec::new(&grouped.root, &socket).tier_code(
        &grouped.code,
        None,
        false,
    ));
    assert_eq!(
        server.ready["code_placement"],
        json!("cycle"),
        "the placement is echoed beside the width: {}",
        server.ready
    );
    assert_eq!(
        server.ready["code_extent_ranges"],
        json!(4),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("connect cycle grouped");
    let placement: Value = client.ok(json!({"op": "code_placement"}));
    assert_eq!(placement["mode"], json!("cycle"), "{placement}");
    assert_eq!(placement["durable"], json!(true), "{placement}");
    assert_eq!(placement["marker_bytes"], json!(108), "{placement}");
    let extents = extents_of(&mut client);
    assert_extent_status(&extents);
    assert_eq!(extents["width"], json!(4), "{extents}");
    assert_eq!(extents["extents"], json!(1), "{extents}");
    assert_eq!(extents["external_ranges"], json!(4), "{extents}");
    stop(&mut server, &mut client);

    let report = extent_status(&grouped.root, &grouped.code);
    assert_extent_status(&report);
    assert_eq!(report, extents, "the grouped census changed on reopen");
    assert_qex_matches(&grouped.code, &report);
    let layout = code_cli("status", &grouped.root, &grouped.code, &["--code-layout"]);
    assert_eq!(layout["mode"], json!("cycle"), "{layout}");
    assert_eq!(layout["durable"], json!(true), "{layout}");
}

#[test]
fn a_narrow_and_a_wide_layout_each_report_their_own_census() {
    let narrow_temp = workspace();
    let narrow = seed_grouped(&narrow_temp, 16, 2);
    let narrow_state = extent_status(&narrow.root, &narrow.code);
    assert_extent_status(&narrow_state);
    assert_eq!(narrow_state["width"], json!(2), "{narrow_state}");
    assert_eq!(narrow_state["extents"], json!(4), "{narrow_state}");
    assert_qex_matches(&narrow.code, &narrow_state);

    let wide_temp = workspace();
    let wide = seed_grouped(&wide_temp, 16, 8);
    let wide_state = extent_status(&wide.root, &wide.code);
    assert_extent_status(&wide_state);
    assert_eq!(wide_state["width"], json!(8), "{wide_state}");
    assert_eq!(wide_state["extents"], json!(1), "{wide_state}");
    assert_qex_matches(&wide.code, &wide_state);

    assert!(
        qex_files(&narrow.code).len() > qex_files(&wide.code).len(),
        "a narrower width needs more group files"
    );
    for state in [&narrow_state, &wide_state] {
        assert_eq!(
            state["reference_bytes"],
            json!(state["external_ranges"].as_u64().expect("ranges") * REFERENCE_BYTES),
            "{state}"
        );
        assert_eq!(state["marker_bytes"], json!(MARKER_BYTES), "{state}");
    }
}
