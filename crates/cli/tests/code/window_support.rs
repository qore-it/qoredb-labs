//! Shared fixtures for the mask modes: the exact `code_window` report
//! contract, a bound seeding run that keeps the live reports of one bind, and
//! the reconstructed per-range masks.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::harness::*;
use crate::layout::*;
use crate::support::*;
use crate::wire::*;

pub const WINDOW_FIELDS: [&str; 17] = [
    "store_id",
    "head",
    "external_through",
    "external_ranges",
    "mode",
    "limit",
    "decisions",
    "visible_ranges",
    "preview_ranges",
    "preview_bytes",
    "max_visible",
    "max_backlog",
    "edits",
    "planning_us",
    "max_planning_us",
    "last_visible",
    "last_mask",
];

/// The exact field set, type and mode-dependent limit of `{"op":"code_window"}`.
pub fn assert_window(state: &Value) {
    let fields = state
        .as_object()
        .unwrap_or_else(|| panic!("code_window is not an object: {state}"));
    let mut found: Vec<&str> = fields.keys().map(String::as_str).collect();
    found.sort_unstable();
    let mut expected = WINDOW_FIELDS.to_vec();
    expected.sort_unstable();
    assert_eq!(found, expected, "code_window field set: {state}");
    assert!(
        state["store_id"]
            .as_array()
            .is_some_and(|id| id.len() == 16),
        "{state}"
    );
    let mode = state["mode"]
        .as_str()
        .unwrap_or_else(|| panic!("code_window mode is not a string: {state}"));
    assert!(MODES.contains(&mode), "unknown code_window mode: {state}");
    for field in [
        "head",
        "external_through",
        "external_ranges",
        "limit",
        "decisions",
        "visible_ranges",
        "preview_ranges",
        "preview_bytes",
        "max_visible",
        "max_backlog",
        "edits",
        "planning_us",
        "max_planning_us",
        "last_visible",
    ] {
        assert!(
            state[field].as_u64().is_some(),
            "{field} is not a count: {state}"
        );
    }
    let limit = match mode {
        "online" => 1,
        "window" => 9,
        _ => 0,
    };
    assert_eq!(state["limit"], json!(limit), "limit for {mode}: {state}");
    assert!(
        state["last_mask"]
            .as_u64()
            .is_none_or(|mask| mask < MASKS as u64),
        "last_mask is not a mask or null: {state}"
    );
    if state["last_mask"].is_null() {
        assert_eq!(
            state["last_visible"],
            json!(0),
            "a bind before its first decision has no last choice: {state}"
        );
    } else {
        assert!(
            state["last_visible"]
                .as_u64()
                .is_some_and(|visible| visible >= 1),
            "a last choice reports at least its selected range: {state}"
        );
    }
    assert!(
        state["max_planning_us"].as_u64() <= state["planning_us"].as_u64(),
        "peak planning time exceeds total planning time: {state}"
    );
}

pub struct MaskRun {
    pub root: PathBuf,
    pub code: PathBuf,
    pub transactions: u64,
    pub external_ranges: u64,
    pub window: Value,
    pub placement: Value,
    pub objects: Vec<Placed>,
}

/// Seeds a coded store through a bound `serve` with an explicit mask mode, then
/// returns the live placement and window reports captured on that same bind and
/// the reconstructed objects.
pub fn mask_run(
    temp: &tempfile::TempDir,
    transactions: u64,
    mode: &str,
    interval_ms: u64,
) -> MaskRun {
    let (root, _info) = init_store(temp);
    let code = code_root(temp, &format!("{mode}-code"));
    let socket = temp.path().join(format!("{mode}.sock"));
    let spec = ServeSpec::new(&root, &socket)
        .partition(2, 0, 1)
        .tier_code(&code, Some(interval_ms), false)
        .placement(mode);
    let mut server = Server::start(&spec);
    assert_eq!(
        server.ready["code_placement"],
        json!(mode),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("connect mask server");
    for index in 1..=transactions {
        let (entity, payload) = seed_document(index);
        let sequence = client.ok(commit(
            &format!("{mode}-{index}"),
            vec![put_at(&entity, index as i64, &payload)],
        ))["sequence"]
            .as_u64()
            .expect("commit sequence");
        assert_eq!(sequence, index);
    }
    wait(&mut client, json!({"op": "partitions"}), |state| {
        state["through"] == json!(transactions)
    });
    let ranges = transactions.div_ceil(2);
    let tier = wait(&mut client, json!({"op": "tier_code"}), |state| {
        state["external_through"] == json!(transactions)
            && state["external_ranges"] == json!(ranges)
    });
    let window = client.ok(json!({"op": "code_window"}));
    let placement = client.ok(json!({"op": "code_placement"}));

    let document = temp.path().join(format!("{mode}-window.json"));
    fs::write(&document, "{\"op\":\"code_window\"}").expect("write window request");
    let requested = cli(&["request", "--socket", path_of(&socket), path_of(&document)]);
    assert_eq!(
        requested, window,
        "the request document differs from the live window"
    );

    let objects = placed_objects(&code, ranges);
    stop_server(&mut server, &mut client);
    MaskRun {
        root,
        code,
        transactions,
        external_ranges: tier["external_ranges"].as_u64().expect("ranges"),
        window,
        placement,
        objects,
    }
}

pub fn masks_of(objects: &[Placed]) -> Vec<u8> {
    objects
        .iter()
        .map(|object| mask_of(&object.slots))
        .collect()
}
