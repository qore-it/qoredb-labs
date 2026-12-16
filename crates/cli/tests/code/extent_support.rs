//! Fixtures for the opt-in grouped extent layout: a coded root, serve specs
//! with an explicit width, independent `.qex` accounting that never trusts the
//! engine's own census, and the twelve-field status contract.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::harness::*;
use crate::shards::assert_code_status;
use crate::support::{SLOTS, code_cli, code_root, seed_document, shard_files, slot_shards, wait};
use crate::wire::{Client, commit, graceful_shutdown, put_at};

/// Every field `code_extents` and `status --extent-layout` report.
pub const EXTENT_FIELDS: [&str; 12] = [
    "store_id",
    "head",
    "external_through",
    "external_ranges",
    "external_bytes",
    "width",
    "durable",
    "extents",
    "files",
    "coded_bytes",
    "marker_bytes",
    "reference_bytes",
];

/// Every field `code_workers` reports for one bind.
pub const WORKER_FIELDS: [&str; 14] = [
    "store_id",
    "head",
    "transfers",
    "max_transfer_ranges",
    "max_transfer_bytes",
    "scrub_batch",
    "scrub_lanes",
    "turns",
    "units",
    "max_batch_units",
    "max_live_lanes",
    "max_batch_bytes",
    "scrub_us",
    "max_scrub_us",
];

pub const MARKER_BYTES: u64 = 64;
pub const REFERENCE_BYTES: u64 = 76;

/// Grouped extent files below every slot directory.
pub fn qex_files(code: &Path) -> Vec<PathBuf> {
    shard_files(code)
        .into_iter()
        .filter(|path| path.extension().is_some_and(|kind| kind == "qex"))
        .collect()
}

pub fn conventional_files(code: &Path) -> Vec<PathBuf> {
    shard_files(code)
        .into_iter()
        .filter(|path| path.extension().is_some_and(|kind| kind == "q42"))
        .collect()
}

/// Total bytes of the grouped files, which must equal the coded census.
pub fn qex_bytes(code: &Path) -> u64 {
    qex_files(code)
        .iter()
        .map(|path| fs::metadata(path).expect("stat grouped file").len())
        .sum()
}

pub fn count(value: &Value, label: &str) -> u64 {
    value
        .as_u64()
        .unwrap_or_else(|| panic!("{label} is not a count: {value}"))
}

pub fn extents_of(client: &mut Client) -> Value {
    client.ok(json!({"op": "code_extents"}))
}

pub fn workers_of(client: &mut Client) -> Value {
    client.ok(json!({"op": "code_workers"}))
}

/// Runs one operator command with `--extent-layout --tier-code`.
pub fn extent_status(root: &Path, code: &Path) -> Value {
    code_cli("status", root, code, &["--extent-layout"])
}

/// The exact field set, types and durable charges of the grouped report.
pub fn assert_extent_status(state: &Value) {
    let object = state
        .as_object()
        .unwrap_or_else(|| panic!("extent status is not an object: {state}"));
    let mut found: Vec<&str> = object.keys().map(String::as_str).collect();
    found.sort_unstable();
    let mut expected = EXTENT_FIELDS.to_vec();
    expected.sort_unstable();
    assert_eq!(found, expected, "extent field set: {state}");
    assert_store_id(&state["store_id"]);
    for field in [
        "head",
        "external_through",
        "external_ranges",
        "external_bytes",
        "width",
        "extents",
        "files",
        "coded_bytes",
        "marker_bytes",
        "reference_bytes",
    ] {
        count(&state[field], field);
    }
    let durable = state["durable"]
        .as_bool()
        .unwrap_or_else(|| panic!("durable is not a boolean: {state}"));
    let width = count(&state["width"], "width");
    let ranges = count(&state["external_ranges"], "external_ranges");
    assert!(
        width == 0 || (2..=256).contains(&width),
        "a committed width is 2..=256: {state}"
    );
    if width == 0 {
        assert!(!durable, "a width is committed only with a marker: {state}");
    }
    if !durable {
        assert_eq!(state["marker_bytes"], json!(0), "{state}");
        assert_eq!(state["reference_bytes"], json!(0), "{state}");
        assert_eq!(state["extents"], json!(0), "{state}");
        assert_eq!(state["files"], json!(0), "{state}");
        assert_eq!(state["coded_bytes"], json!(0), "{state}");
    } else {
        assert_eq!(
            state["marker_bytes"],
            json!(MARKER_BYTES),
            "a grouped layout installs the 64-byte marker: {state}"
        );
        assert_eq!(
            state["reference_bytes"],
            json!(ranges * REFERENCE_BYTES),
            "76 reference bytes per range: {state}"
        );
        let extents = count(&state["extents"], "extents");
        assert!(
            ranges.div_ceil(width) <= extents && extents <= ranges,
            "group count disagrees with {ranges} ranges at width {width}: {state}"
        );
        let files = count(&state["files"], "files");
        assert!(
            (4 * extents..=8 * extents).contains(&files),
            "four to eight populated slots per group: {state}"
        );
        let coded = count(&state["coded_bytes"], "coded_bytes");
        assert_eq!(coded % 4, 0, "four roles per range: {state}");
    }
}

/// The grouped files must account for exactly the reported census.
pub fn assert_qex_matches(code: &Path, state: &Value) {
    let files = qex_files(code);
    assert_eq!(
        files.len() as u64,
        count(&state["files"], "files"),
        "grouped file count disagrees with the census: {files:?}"
    );
    assert_eq!(
        qex_bytes(code),
        count(&state["coded_bytes"], "coded_bytes"),
        "grouped file bytes disagree with the census"
    );
    for slot in 0..SLOTS {
        for path in slot_shards(code, slot) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            assert!(
                name.ends_with(".qex"),
                "slot-{slot} kept a non-grouped file {name}"
            );
            let stem = name.strip_suffix(".qex").expect("qex suffix");
            assert_eq!(stem.len(), 64, "grouped name is 64 hex: {name}");
            assert!(
                stem.bytes().all(|byte| byte.is_ascii_hexdigit()),
                "grouped name is not hex: {name}"
            );
        }
    }
}

/// Relationships every bind must report, independent of the width.
pub fn assert_workers(state: &Value) {
    for field in WORKER_FIELDS {
        assert!(
            state.get(field).is_some(),
            "code workers misses {field}: {state}"
        );
    }
    assert_store_id(&state["store_id"]);
    for field in [
        "head",
        "transfers",
        "max_transfer_ranges",
        "max_transfer_bytes",
        "scrub_batch",
        "scrub_lanes",
        "turns",
        "units",
        "max_batch_units",
        "max_live_lanes",
        "max_batch_bytes",
        "scrub_us",
        "max_scrub_us",
    ] {
        count(&state[field], field);
    }
    let batch = count(&state["scrub_batch"], "scrub_batch");
    let lanes = count(&state["scrub_lanes"], "scrub_lanes");
    assert!(
        count(&state["max_batch_units"], "max_batch_units") <= batch,
        "a turn cannot exceed the batch: {state}"
    );
    assert!(
        count(&state["max_live_lanes"], "max_live_lanes") <= lanes,
        "the live lanes cannot exceed the configured lanes: {state}"
    );
    assert!(
        count(&state["units"], "units")
            <= count(&state["turns"], "turns")
                * count(&state["max_batch_units"], "max_batch_units"),
        "cumulative units exceed one batch per turn: {state}"
    );
    assert!(
        count(&state["scrub_us"], "scrub_us") >= count(&state["max_scrub_us"], "max_scrub_us"),
        "the largest step exceeds the total: {state}"
    );
}

pub fn describe(code: &Path) -> Vec<(String, u64)> {
    qex_files(code)
        .into_iter()
        .map(|file| {
            let name = file
                .strip_prefix(code)
                .unwrap_or(&file)
                .to_string_lossy()
                .into_owned();
            let length = fs::metadata(&file).expect("stat grouped file").len();
            (name, length)
        })
        .collect()
}

pub struct Grouped {
    pub root: PathBuf,
    pub code: PathBuf,
    pub socket: PathBuf,
    pub transactions: u64,
    pub ranges: u64,
    pub width: u64,
    pub extents: Value,
    pub workers: Value,
}

pub fn grouped_spec(root: &Path, socket: &Path, code: &Path, width: usize) -> ServeSpec {
    ServeSpec::new(root, socket)
        .tier_code(code, None, false)
        .extents(width)
}

/// Commits a fixed history with transfers paused so the whole history seals,
/// then transfers that backlog in one bind, which is what lets one bind group
/// several sealed ranges into one physical extent.
pub fn seed_grouped(temp: &tempfile::TempDir, transactions: u64, width: usize) -> Grouped {
    seed_grouped_as(temp, transactions, width, None)
}

pub fn seed_grouped_as(
    temp: &tempfile::TempDir,
    transactions: u64,
    width: usize,
    placement: Option<&str>,
) -> Grouped {
    let (root, _info) = init_store(temp);
    let code = code_root(temp, &format!("grouped-{width}"));
    let seal_socket = temp.path().join(format!("grouped-{width}-seal.sock"));
    let mut seal = ServeSpec::new(&root, &seal_socket)
        .partition(2, 0, 1)
        .tier_code(&code, None, true)
        .extents(width);
    if let Some(mode) = placement {
        seal.extra.push("--code-placement".into());
        seal.extra.push(mode.into());
    }
    let mut server = Server::start(&seal);
    let mut client = Client::connect(&seal_socket).expect("connect grouped seal");
    for index in 1..=transactions {
        let (entity, payload) = seed_document(index);
        let sequence = client.ok(commit(
            &format!("grouped-{width}-{index}"),
            vec![put_at(&entity, index as i64, &payload)],
        ))["sequence"]
            .as_u64()
            .expect("commit sequence");
        assert_eq!(sequence, index);
    }
    wait(&mut client, json!({"op": "partitions"}), |state| {
        state["through"] == json!(transactions)
    });
    assert!(
        qex_files(&code).is_empty(),
        "a paused tier transfers nothing while sealing"
    );
    assert!(graceful_shutdown(&mut client));
    assert!(
        server
            .wait_exit(std::time::Duration::from_secs(10))
            .success()
    );
    drop(client);

    let socket = temp.path().join(format!("grouped-{width}.sock"));
    let mut move_spec = ServeSpec::new(&root, &socket)
        .tier_code(&code, Some(1), false)
        .extents(width);
    if let Some(mode) = placement {
        move_spec.extra.push("--code-placement".into());
        move_spec.extra.push(mode.into());
    }
    let mut server = Server::start(&move_spec);
    assert_eq!(
        server.ready["code_extent_ranges"],
        json!(width),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("connect grouped transfer");
    let state = wait(&mut client, json!({"op": "tier_code"}), |state| {
        state["external_through"] == json!(transactions)
    });
    assert_code_status(&state);
    let extents = extents_of(&mut client);
    assert_extent_status(&extents);
    assert_eq!(extents["durable"], json!(true), "{extents}");
    assert_eq!(extents["width"], json!(width), "{extents}");
    let workers = workers_of(&mut client);
    assert_workers(&workers);
    assert!(graceful_shutdown(&mut client));
    assert!(
        server
            .wait_exit(std::time::Duration::from_secs(10))
            .success()
    );
    drop(client);
    Grouped {
        root,
        code,
        socket,
        transactions,
        ranges: state["external_ranges"].as_u64().expect("ranges"),
        width: width as u64,
        extents,
        workers,
    }
}
