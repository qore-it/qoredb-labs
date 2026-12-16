//! Mask-mode coded placement through the operator CLI: admission of `online`
//! and `window` before any store open, the irreversible 172-byte marker, the
//! greedy online rule, inherited placement and foreign-marker refusals. The
//! empty and pre-sealed lifecycle and the help contracts are next door.

use serde_json::{Value, json};

use crate::harness::*;
use crate::layout::*;
use crate::support::*;
use crate::window_support::*;
use crate::wire::*;

#[test]
fn mask_modes_require_a_coded_tier_before_any_store_is_opened() {
    let temp = workspace();
    let code = code_root(&temp, "admission-code");
    let missing = temp.path().join("missing");
    let socket = temp.path().join("admission.sock");

    for mode in ["online", "window"] {
        let output = run_cli(&[
            "serve",
            path_of(&missing),
            "--socket",
            path_of(&socket),
            "--code-placement",
            mode,
        ]);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert_stderr(&output, "--code-placement requires --tier-code");
        assert!(!missing.exists(), "{mode} created a store");
    }

    let output = run_cli(&[
        "serve",
        path_of(&missing),
        "--socket",
        path_of(&socket),
        "--tier-pool",
        path_of(&code),
        "--code-placement",
        "window",
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_stderr(&output, "--code-placement requires --tier-code");

    let output = run_cli(&[
        "serve",
        path_of(&missing),
        "--socket",
        path_of(&socket),
        "--tier-code",
        path_of(&code),
        "--code-placement",
        "wide",
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_stderr(
        &output,
        "--code-placement must be digest, cycle or balanced, got \"wide\"",
    );
    assert_stderr(&output, "original placement family");
    assert_stderr(&output, "online or window");

    let output = run_cli(&[
        "serve",
        path_of(&missing),
        "--socket",
        path_of(&socket),
        "--tier-code",
        path_of(&code),
        "--code-placement=",
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_stderr(
        &output,
        "--code-placement must be digest, cycle or balanced, got \"\"",
    );

    for mode in ["online", "window"] {
        let output = run_cli(&[
            "serve",
            path_of(&missing),
            "--socket",
            path_of(&socket),
            "--tier-code",
            path_of(&code),
            "--code-placement",
            mode,
        ]);
        assert_ne!(
            output.status.code(),
            Some(2),
            "a valid {mode} placement must reach the store open: {output:?}"
        );
        assert!(!socket.exists(), "{mode} bound a socket");
    }

    let output = run_cli(&[
        "status",
        path_of(&missing),
        "--tier-code",
        path_of(&code),
        "--code-placement",
        "window",
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_stderr(&output, "unknown flag --code-placement");
}

#[test]
fn online_places_each_range_by_the_lexicographic_link_rule() {
    let temp = workspace();
    let run = mask_run(&temp, 8, "online", 25);
    assert_eq!(run.objects.len() as u64, run.external_ranges);

    let placement = &run.placement;
    assert_placement_status(placement);
    assert_eq!(placement["mode"], json!("online"), "{placement}");
    assert_eq!(placement["durable"], json!(true), "{placement}");
    assert_eq!(
        placement["marker_bytes"],
        json!(MASK_MARKER_BYTES),
        "{placement}"
    );
    assert_mask_placement(placement, &run.objects);
    assert_eq!(
        masks_of(&run.objects),
        online_masks(&run.objects),
        "online left the greedy mask rule"
    );

    let window = &run.window;
    assert_window(window);
    assert_eq!(window["mode"], json!("online"), "{window}");
    assert_eq!(window["limit"], json!(1), "{window}");
    assert_eq!(
        window["decisions"],
        json!(run.external_ranges),
        "one decision per sealed range: {window}"
    );
    assert_eq!(
        window["visible_ranges"], window["decisions"],
        "one visible range per online decision: {window}"
    );
    assert_eq!(window["max_visible"], json!(1), "width one: {window}");
    assert_eq!(window["last_visible"], json!(1), "{window}");
    assert_eq!(
        window["edits"],
        json!(0),
        "no improvements online: {window}"
    );
    assert_eq!(window["preview_ranges"], json!(0), "{window}");
    assert_eq!(window["preview_bytes"], json!(0), "{window}");
    let last = mask_of(&run.objects.last().expect("one placed range").slots);
    assert_eq!(window["last_mask"], json!(last), "{window}");

    let status = placement_status(&run.root, &run.code);
    assert_eq!(status, *placement, "status differs from the live placement");
}

#[test]
fn window_publishes_one_choice_from_its_sealed_window() {
    let temp = workspace();
    let run = mask_run(&temp, 18, "window", 100);
    assert_eq!(run.objects.len() as u64, run.external_ranges);

    let placement = &run.placement;
    assert_placement_status(placement);
    assert_eq!(placement["mode"], json!("window"), "{placement}");
    assert_eq!(placement["durable"], json!(true), "{placement}");
    assert_eq!(
        placement["marker_bytes"],
        json!(MASK_MARKER_BYTES),
        "{placement}"
    );
    assert_mask_placement(placement, &run.objects);

    let window = &run.window;
    assert_window(window);
    assert_eq!(window["mode"], json!("window"), "{window}");
    assert_eq!(window["limit"], json!(9), "{window}");
    assert_eq!(
        window["decisions"],
        json!(run.external_ranges),
        "only the first choice is published: {window}"
    );
    assert!(
        window["visible_ranges"].as_u64().expect("visible")
            >= window["decisions"].as_u64().expect("decisions"),
        "every window decision sees its selected range: {window}"
    );
    assert!(
        window["visible_ranges"].as_u64().expect("visible")
            <= 9 * window["decisions"].as_u64().expect("decisions"),
        "the window saw more than nine sealed ranges per decision: {window}"
    );
    assert!(
        window["max_visible"].as_u64().expect("max visible") <= 9,
        "the window saw more than nine sealed ranges: {window}"
    );
    assert!(
        window["max_visible"].as_u64().expect("max visible") >= 1,
        "{window}"
    );
    assert_eq!(
        window["last_visible"],
        json!(1),
        "the drained window published its last range alone: {window}"
    );
    assert!(
        window["edits"].as_u64().expect("edits") <= 32 * run.external_ranges,
        "improvements are not bounded: {window}"
    );
    assert!(
        window["preview_ranges"].as_u64().expect("preview ranges") <= run.external_ranges,
        "a later range was charged twice: {window}"
    );
    assert!(
        window["preview_bytes"].as_u64().expect("preview bytes")
            >= window["preview_ranges"].as_u64().expect("preview ranges"),
        "preview ranges carry at least one encoded byte each: {window}"
    );
    let last = mask_of(&run.objects.last().expect("one placed range").slots);
    assert_eq!(window["last_mask"], json!(last), "{window}");
    let drained = online_choice(&run.objects[..run.objects.len() - 1]);
    assert_eq!(
        window["last_mask"],
        json!(drained),
        "a one-range window must reproduce the online choice: {window}"
    );

    let status = placement_status(&run.root, &run.code);
    assert_eq!(status, *placement, "status differs from the live placement");
    let before = fingerprint(&run.code);
    let repeated = placement_status(&run.root, &run.code);
    assert_eq!(repeated, *placement, "the durable mask census moved");
    assert_eq!(
        fingerprint(&run.code),
        before,
        "the report touched the pool"
    );
}

#[test]
fn a_reopened_nine_range_backlog_is_planned_at_once() {
    let temp = workspace();
    let (root, _info) = init_store(&temp);
    let code = code_root(&temp, "backlog-code");
    let seed_socket = temp.path().join("seal.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &seed_socket)
            .partition(2, 0, 1)
            .tier_code(&code, None, true),
    );
    let mut client = Client::connect(&seed_socket).expect("connect sealing server");
    for index in 1..=18 {
        let (entity, payload) = seed_document(index);
        let sequence = client.ok(commit(
            &format!("backlog-{index}"),
            vec![put_at(&entity, index as i64, &payload)],
        ))["sequence"]
            .as_u64()
            .expect("commit sequence");
        assert_eq!(sequence, index);
    }
    wait(&mut client, json!({"op": "partitions"}), |state| {
        state["through"] == json!(18)
    });
    let sealed = client.ok(json!({"op": "tier_code"}));
    assert_eq!(sealed["external_ranges"], json!(0), "{sealed}");
    stop_server(&mut server, &mut client);

    let socket = temp.path().join("window.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .partition(2, 0, 1)
            .tier_code(&code, Some(5), false)
            .placement("window"),
    );
    assert_eq!(
        server.ready["code_placement"],
        json!("window"),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("connect backlog window");
    let tier = wait(&mut client, json!({"op": "tier_code"}), |state| {
        state["external_through"] == json!(18) && state["external_ranges"] == json!(9)
    });
    assert_eq!(tier["enabled"], json!(true), "{tier}");
    let window = client.ok(json!({"op": "code_window"}));
    assert_window(&window);
    assert_eq!(window["limit"], json!(9), "{window}");
    assert_eq!(window["decisions"], json!(9), "{window}");
    assert_eq!(
        window["max_backlog"],
        json!(9),
        "every sealed range waited for placement: {window}"
    );
    assert_eq!(
        window["max_visible"],
        json!(9),
        "the first decision saw the whole sealed backlog: {window}"
    );
    assert!(
        window["visible_ranges"].as_u64().expect("visible") >= 9,
        "the whole backlog was visible once: {window}"
    );
    assert!(
        window["preview_ranges"].as_u64().expect("preview ranges") >= 8,
        "the nine-range horizon charged its later sealed ranges: {window}"
    );
    assert!(
        window["preview_bytes"].as_u64().expect("preview bytes") > 0,
        "a preview range has an encoded length: {window}"
    );
    assert!(
        window["edits"].as_u64().expect("edits") <= 32 * 9,
        "improvements stay bounded: {window}"
    );
    assert_eq!(window["last_visible"], json!(1), "{window}");

    let objects = placed_objects(&code, 9);
    assert_mask_placement(&client.ok(json!({"op": "code_placement"})), &objects);
    assert_eq!(
        window["last_mask"],
        json!(mask_of(&objects.last().expect("placed").slots)),
        "{window}"
    );
    assert_eq!(
        window["last_mask"],
        json!(online_choice(&objects[..objects.len() - 1])),
        "the drained window must reproduce the online choice: {window}"
    );
    stop_server(&mut server, &mut client);

    let status = placement_status(&root, &code);
    assert_placement_status(&status);
    assert_eq!(status["mode"], json!("window"), "{status}");
    assert_eq!(status["durable"], json!(true), "{status}");
    assert_mask_placement(&status, &objects);
}

#[test]
fn mask_modes_are_inherited_and_keep_placing() {
    let temp = workspace();
    let run = mask_run(&temp, 4, "online", 25);
    let socket = temp.path().join("inherit.sock");
    let spec = placement_spec(&run.root, &socket, &run.code).partition(2, 0, 1);
    let mut server = Server::start(&spec);
    assert_eq!(
        server.ready["code_placement"],
        json!("online"),
        "the mask mode must be inherited: {}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("connect inherited");
    let cold = client.ok(json!({"op": "code_window"}));
    assert_window(&cold);
    assert_eq!(cold["decisions"], json!(0), "a rebind decided: {cold}");
    assert_eq!(cold["last_mask"], Value::Null, "{cold}");
    assert_eq!(cold["last_visible"], json!(0), "{cold}");

    for index in run.transactions + 1..=run.transactions + 2 {
        let (entity, payload) = seed_document(index);
        let sequence = client.ok(commit(
            &format!("inherit-{index}"),
            vec![put_at(&entity, index as i64, &payload)],
        ))["sequence"]
            .as_u64()
            .expect("commit sequence");
        assert_eq!(sequence, index);
    }
    let head = run.transactions + 2;
    wait(&mut client, json!({"op": "partitions"}), |state| {
        state["through"] == json!(head)
    });
    let tier = wait(&mut client, json!({"op": "tier_code"}), |state| {
        state["external_through"] == json!(head)
            && state["external_ranges"] == json!(run.external_ranges + 1)
    });
    assert_eq!(tier["enabled"], json!(true), "{tier}");
    let window = client.ok(json!({"op": "code_window"}));
    assert_window(&window);
    assert_eq!(
        window["decisions"],
        json!(1),
        "counters are per bind: {window}"
    );
    let objects = placed_objects(&run.code, run.external_ranges + 1);
    assert_eq!(
        masks_of(&objects),
        online_masks(&objects),
        "the inherited bind left the greedy mask rule"
    );
    assert_eq!(
        window["last_mask"],
        json!(mask_of(&objects.last().expect("placed").slots)),
        "{window}"
    );
    stop_server(&mut server, &mut client);

    let status = placement_status(&run.root, &run.code);
    assert_placement_status(&status);
    assert_eq!(status["mode"], json!("online"), "{status}");
    assert_eq!(status["durable"], json!(true), "{status}");
    assert_mask_placement(&status, &objects);
}

#[test]
fn a_foreign_marker_refuses_every_other_mode() {
    let balanced_temp = workspace();
    let balanced = seed_placed(&balanced_temp, 4, Some("balanced"));
    for mode in ["online", "window"] {
        let socket = balanced_temp.path().join(format!("{mode}.sock"));
        let spec = placement_with(&balanced.root, &socket, &balanced.code, mode);
        refused_placement(&spec, mode);
    }

    let window_temp = workspace();
    let window = seed_placed(&window_temp, 4, Some("window"));
    for mode in ["digest", "cycle", "balanced", "online"] {
        let socket = window_temp.path().join(format!("window-{mode}.sock"));
        let spec = placement_with(&window.root, &socket, &window.code, mode);
        refused_placement(&spec, mode);
    }
    let same = window_temp.path().join("window-same.sock");
    let mut server = Server::start(&placement_with(&window.root, &same, &window.code, "window"));
    assert_eq!(
        server.ready["code_placement"],
        json!("window"),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&same).expect("connect same window mode");
    stop_server(&mut server, &mut client);

    let online_temp = workspace();
    let online = seed_placed(&online_temp, 4, Some("online"));
    for mode in ["digest", "window"] {
        let socket = online_temp.path().join(format!("online-{mode}.sock"));
        let spec = placement_with(&online.root, &socket, &online.code, mode);
        refused_placement(&spec, mode);
    }
}

fn assert_stderr(output: &std::process::Output, needle: &str) {
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(text.contains(needle), "stderr misses {needle:?}: {text}");
}
