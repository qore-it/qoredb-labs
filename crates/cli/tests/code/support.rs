//! Fixtures for the systematic (4,2) coded pool: a real code root with eight
//! slot directories, a seeded history served through `qoredb serve`, bounded
//! status waits, and independent shard reconstruction that never trusts a
//! stored digest or the engine's own placement code.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::harness::*;
use crate::shards::{assert_code_status, assert_four_shards};
use crate::wire::*;

pub const SLOTS: usize = 8;
pub const PAIRS: usize = 4;

impl ServeSpec {
    /// Systematic (4,2) coded pool instead of a single strict tier directory.
    pub fn tier_code(mut self, directory: &Path, milliseconds: Option<u64>, paused: bool) -> Self {
        self.extra.push("--tier-code".into());
        self.extra.push(directory.as_os_str().to_owned());
        if let Some(milliseconds) = milliseconds {
            self.extra.push("--tier-ms".into());
            self.extra.push(milliseconds.to_string().into());
        }
        if paused {
            self.extra.push("--tier-paused".into());
        }
        self
    }
}

pub fn slot_dir(code: &Path, slot: usize) -> PathBuf {
    code.join(format!("slot-{slot}"))
}

/// Creates a code root with the eight real slot directories below it.
pub fn code_root(temp: &tempfile::TempDir, name: &str) -> PathBuf {
    let code = temp.path().join(name);
    fs::create_dir(&code).expect("create code root");
    for slot in 0..SLOTS {
        fs::create_dir(slot_dir(&code, slot)).expect("create code slot");
    }
    code
}

/// Regular shard files directly below one slot, sorted by name.
pub fn slot_shards(code: &Path, slot: usize) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(slot_dir(code, slot))
        .unwrap_or_else(|error| panic!("read slot-{slot}: {error}"))
        .map(|entry| entry.expect("slot entry").path())
        .filter(|path| path.is_file())
        .collect();
    files.sort();
    files
}

pub fn shard_files(code: &Path) -> Vec<PathBuf> {
    (0..SLOTS)
        .flat_map(|slot| slot_shards(code, slot))
        .collect()
}

pub fn nonempty_slots(code: &Path) -> Vec<usize> {
    (0..SLOTS)
        .filter(|slot| !slot_shards(code, *slot).is_empty())
        .collect()
}

pub fn delete_pair_shards(code: &Path, pair: usize) {
    for slot in [pair * 2, pair * 2 + 1] {
        for file in slot_shards(code, slot) {
            fs::remove_file(&file).expect("remove pair shard");
        }
    }
}

pub fn remove_slot_dir(code: &Path, slot: usize) -> PathBuf {
    let hidden = code
        .parent()
        .expect("code parent")
        .join(format!("removed-slot-{slot}"));
    fs::rename(slot_dir(code, slot), &hidden).expect("rename slot directory");
    hidden
}

pub fn restore_slot_dir(code: &Path, hidden: &Path, slot: usize) {
    let target = slot_dir(code, slot);
    if target.exists() {
        fs::remove_dir_all(&target).expect("clear recreated slot directory");
    }
    fs::rename(hidden, target).expect("restore slot directory");
}

/// Bits 0..7 of the slot directories that exist below the code root.
pub fn slot_mask(code: &Path) -> u64 {
    (0..SLOTS).fold(0u64, |mask, slot| {
        if slot_dir(code, slot).is_dir() {
            mask | (1 << slot)
        } else {
            mask
        }
    })
}

pub fn cli(args: &[&str]) -> Value {
    stdout_json(&run_cli(args))
}

pub fn stdout_lines(output: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("stdout line JSON"))
        .collect()
}

/// Runs one operator command against a code-attached store and returns output.
pub fn code_run(command: &str, root: &Path, code: &Path, extra: &[&str]) -> Output {
    let root = path_of(root);
    let code = path_of(code);
    let mut argv: Vec<&str> = vec![command, root];
    argv.extend_from_slice(extra);
    argv.push("--tier-code");
    argv.push(code);
    run_cli(&argv)
}

/// Runs one operator command against a code-attached store, asserting success.
pub fn code_cli(command: &str, root: &Path, code: &Path, extra: &[&str]) -> Value {
    let output = code_run(command, root, code, extra);
    assert_success(&output, command);
    stdout_json(&output)
}

pub fn path_of(path: &Path) -> &str {
    path.to_str().expect("utf-8 path")
}

pub fn stop_server(server: &mut Server, client: &mut Client) {
    assert!(graceful_shutdown(client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

pub fn placement_status(root: &Path, code: &Path) -> Value {
    code_cli("status", root, code, &["--code-layout"])
}

impl ServeSpec {
    /// Explicit coded placement mode on an already attached code pool.
    pub fn placement(mut self, mode: &str) -> Self {
        self.extra.push("--code-placement".into());
        self.extra.push(mode.into());
        self
    }

    /// Opt-in immutable grouped files of `width` sealed ranges per group.
    pub fn extents(mut self, width: usize) -> Self {
        self.extra.push("--code-extent-ranges".into());
        self.extra.push(width.to_string().into());
        self
    }
}

/// Coded attachment without extra policy; callers add placement flags to `extra`.
pub fn placement_spec(root: &Path, socket: &Path, code: &Path) -> ServeSpec {
    let mut spec = ServeSpec::new(root, socket);
    spec.extra.push("--tier-code".into());
    spec.extra.push(code.as_os_str().to_owned());
    spec
}

/// Coded attachment with an explicit --code-placement mode.
pub fn placement_with(root: &Path, socket: &Path, code: &Path, mode: &str) -> ServeSpec {
    let mut spec = placement_spec(root, socket, code);
    spec.extra.push("--code-placement".into());
    spec.extra.push(mode.into());
    spec
}

/// A coded serve that must refuse before binding: exit 1, a reason on stderr
/// and no socket.
pub fn refused_placement(spec: &ServeSpec, label: &str) -> String {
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

/// Names, lengths and content digests of every regular file below `dir`.
pub fn fingerprint(dir: &Path) -> Vec<(String, u64, String)> {
    fn walk(root: &Path, dir: &Path, into: &mut Vec<(String, u64, String)>) {
        for entry in fs::read_dir(dir).expect("read fingerprint directory") {
            let path = entry.expect("fingerprint entry").path();
            if path.is_dir() {
                walk(root, &path, into);
                continue;
            }
            let name = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned();
            let bytes = fs::read(&path).expect("read fingerprinted file");
            let digest = sha256(&bytes);
            into.push((name, bytes.len() as u64, digest));
        }
    }
    let mut rows = Vec::new();
    walk(dir, dir, &mut rows);
    rows.sort();
    rows
}

pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn wait(client: &mut Client, request: Value, ready: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let state = client.ok(request.clone());
        if ready(&state) {
            return state;
        }
        assert!(Instant::now() < deadline, "unsettled {request}: {state}");
        thread::sleep(Duration::from_millis(5));
    }
}

pub struct SeededCode {
    pub root: PathBuf,
    pub code: PathBuf,
    pub transactions: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
}

pub fn seed_document(index: u64) -> (String, String) {
    (
        format!("code-doc-{index}"),
        format!("code document {index}"),
    )
}

pub fn expected_payloads(transactions: u64) -> Vec<(String, String)> {
    (1..=transactions).map(seed_document).collect()
}

/// Commits a fixed history through a code-attached server, waits until every
/// sealed range is external, then closes the server.
pub fn seed_code(temp: &tempfile::TempDir, transactions: u64) -> SeededCode {
    let (root, _info) = init_store(temp);
    let code = code_root(temp, "code");
    let socket = temp.path().join("seed.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .partition(2, 0, 1)
            .tier_code(&code, Some(5), false),
    );
    assert_eq!(server.ready["tier_code"], json!(true), "{}", server.ready);
    let mut client = Client::connect(&socket).expect("connect seed server");
    for index in 1..=transactions {
        let (entity, payload) = seed_document(index);
        let sequence = client.ok(commit(
            &format!("code-{index}"),
            vec![put_at(&entity, index as i64, &payload)],
        ))["sequence"]
            .as_u64()
            .expect("commit sequence");
        assert_eq!(sequence, index);
    }
    wait(&mut client, json!({"op": "partitions"}), |state| {
        state["through"] == json!(transactions)
    });
    let state = wait(&mut client, json!({"op": "tier_code"}), |state| {
        state["enabled"] == json!(true)
            && state["external_through"] == json!(transactions)
            && state["external_ranges"].as_u64().unwrap_or(0) >= 2
    });
    assert_code_status(&state);
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    drop(client);

    let external_ranges = state["external_ranges"].as_u64().expect("ranges");
    assert_four_shards(&code, external_ranges);
    SeededCode {
        root,
        code,
        transactions,
        external_through: state["external_through"].as_u64().expect("through"),
        external_ranges,
        external_bytes: state["external_bytes"].as_u64().expect("bytes"),
    }
}

/// Reads every seeded payload back through the operator point read.
pub fn assert_point_payloads(root: &Path, code: &Path, transactions: u64) {
    for (entity, payload) in expected_payloads(transactions) {
        let version = code_cli("point", root, code, &[&entity]);
        assert_eq!(
            version["operation"]["payload"],
            json!(payload),
            "point read of {entity} disagrees: {version}"
        );
    }
}

/// Reads every seeded payload back through a bound server, which owns the store.
pub fn assert_server_points(client: &mut Client, transactions: u64) {
    let cut = client.ok(json!({"op": "pin", "branch": "main"}));
    for (entity, payload) in expected_payloads(transactions) {
        let point = client.ok(json!({
            "op": "point",
            "cut": cut,
            "entity": entity,
            "selector": "latest",
        }));
        assert_eq!(
            point["operation"]["payload"],
            json!(payload),
            "degraded read of {entity} disagreed: {point}"
        );
    }
}

/// Commits one transaction per commit through a code-attached server with an
/// explicit placement, two rows per sealed range, and waits for every range to
/// reach the code pool. `None` leaves the flag out so the committed or default
/// placement applies.
pub fn seed_placed(
    temp: &tempfile::TempDir,
    transactions: u64,
    placement: Option<&str>,
) -> SeededCode {
    let (root, _info) = init_store(temp);
    let code = code_root(temp, "placed");
    let socket = temp.path().join("placed.sock");
    let mut spec =
        ServeSpec::new(&root, &socket)
            .partition(2, 0, 1)
            .tier_code(&code, Some(5), false);
    if let Some(mode) = placement {
        spec.extra.push("--code-placement".into());
        spec.extra.push(mode.into());
    }
    let mut server = Server::start(&spec);
    assert_eq!(server.ready["tier_code"], json!(true), "{}", server.ready);
    assert_eq!(
        server.ready["code_placement"],
        json!(placement.unwrap_or("digest")),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("connect placed server");
    for index in 1..=transactions {
        let (entity, payload) = seed_document(index);
        let sequence = client.ok(commit(
            &format!("placed-{index}"),
            vec![put_at(&entity, index as i64, &payload)],
        ))["sequence"]
            .as_u64()
            .expect("commit sequence");
        assert_eq!(sequence, index);
    }
    wait(&mut client, json!({"op": "partitions"}), |state| {
        state["through"] == json!(transactions)
    });
    let expected_ranges = transactions.div_ceil(2);
    let state = wait(&mut client, json!({"op": "tier_code"}), |state| {
        state["external_through"] == json!(transactions)
            && state["external_ranges"] == json!(expected_ranges)
    });
    assert_code_status(&state);
    assert_eq!(shard_files(&code).len() as u64, 4 * expected_ranges);
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    drop(client);
    SeededCode {
        root,
        code,
        transactions,
        external_through: state["external_through"].as_u64().expect("through"),
        external_ranges: state["external_ranges"].as_u64().expect("ranges"),
        external_bytes: state["external_bytes"].as_u64().expect("bytes"),
    }
}
