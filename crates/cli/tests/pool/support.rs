//! Fixtures for the rotated triple pool: a real pool root with eight slot
//! directories, a seeded history served through `qoredb serve`, bounded
//! status waits and the CLI helpers the pool tests share.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::harness::*;
use crate::wire::*;

pub const SLOTS: usize = 8;

impl ServeSpec {
    /// Rotated triple pool instead of a single strict tier directory.
    pub fn tier_pool(mut self, directory: &Path, milliseconds: Option<u64>, paused: bool) -> Self {
        self.extra.push("--tier-pool".into());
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

pub fn slot_dir(pool: &Path, slot: usize) -> PathBuf {
    pool.join(format!("slot-{slot}"))
}

/// Creates a pool root with the eight real slot directories below it.
pub fn slot_pool(temp: &tempfile::TempDir, name: &str) -> PathBuf {
    let pool = temp.path().join(name);
    fs::create_dir(&pool).expect("create pool root");
    for slot in 0..SLOTS {
        fs::create_dir(slot_dir(&pool, slot)).expect("create pool slot");
    }
    pool
}

/// Regular files directly below one slot, sorted by name.
pub fn slot_files(pool: &Path, slot: usize) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(slot_dir(pool, slot))
        .unwrap_or_else(|error| panic!("read slot-{slot}: {error}"))
        .map(|entry| entry.expect("slot entry").path())
        .filter(|path| path.is_file())
        .collect();
    files.sort();
    files
}

pub fn pool_files(pool: &Path) -> Vec<PathBuf> {
    (0..SLOTS).flat_map(|slot| slot_files(pool, slot)).collect()
}

pub fn nonempty_slots(pool: &Path) -> Vec<usize> {
    (0..SLOTS)
        .filter(|slot| !slot_files(pool, *slot).is_empty())
        .collect()
}

/// Overwrites every file in the slot with trailing garbage, keeping its length.
pub fn corrupt_slot(pool: &Path, slot: usize) {
    for file in slot_files(pool, slot) {
        let length = fs::metadata(&file).expect("stat slot file").len() as usize;
        let mut bytes = fs::read(&file).expect("read slot file");
        assert_eq!(bytes.len(), length);
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = ((index % 251) as u8) ^ 0xa5;
        }
        fs::write(&file, &bytes).expect("rewrite slot file");
    }
}

pub fn delete_slot_files(pool: &Path, slot: usize) {
    for file in slot_files(pool, slot) {
        fs::remove_file(&file).expect("remove slot file");
    }
}

/// Renames a slot directory out of the pool root, leaving it missing.
pub fn remove_slot_dir(pool: &Path, slot: usize) -> PathBuf {
    let hidden = pool
        .parent()
        .expect("pool parent")
        .join(format!("removed-slot-{slot}"));
    fs::rename(slot_dir(pool, slot), &hidden).expect("rename slot directory");
    hidden
}

pub fn restore_slot_dir(pool: &Path, hidden: &Path, slot: usize) {
    let target = slot_dir(pool, slot);
    if target.exists() {
        fs::remove_dir_all(&target).expect("clear recreated slot directory");
    }
    fs::rename(hidden, target).expect("restore slot directory");
}

/// Bits 0..7 of the slot directories that exist below the pool root.
pub fn slot_mask(pool: &Path) -> u64 {
    (0..SLOTS).fold(0u64, |mask, slot| {
        if slot_dir(pool, slot).is_dir() {
            mask | (1 << slot)
        } else {
            mask
        }
    })
}

pub fn cli(args: &[&str]) -> Value {
    stdout_json(&run_cli(args))
}

/// NDJSON command output parsed line by line.
pub fn stdout_lines(output: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("stdout line JSON"))
        .collect()
}

/// Runs one operator command against a pool-attached store and returns output.
pub fn pool_run(command: &str, root: &Path, pool: &Path, extra: &[&str]) -> Output {
    let root = path_of(root);
    let pool = path_of(pool);
    let mut argv: Vec<&str> = vec![command, root];
    argv.extend_from_slice(extra);
    argv.push("--tier-pool");
    argv.push(pool);
    run_cli(&argv)
}

/// Runs one operator command against a pool-attached store, asserting success.
pub fn pool_cli(command: &str, root: &Path, pool: &Path, extra: &[&str]) -> Value {
    let root_text = path_of(root);
    let pool_text = path_of(pool);
    let mut argv: Vec<&str> = vec![command, root_text];
    argv.extend_from_slice(extra);
    argv.push("--tier-pool");
    argv.push(pool_text);
    let output = run_cli(&argv);
    assert_success(&output, command);
    stdout_json(&output)
}

pub fn path_of(path: &Path) -> &str {
    path.to_str().expect("utf-8 path")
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
    use sha2::{Digest, Sha256};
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

/// Three verified copies per sealed range, spread across the slot directories.
/// Copies of one range never share a pair, so no pair can hold more than one
/// copy of each range.
pub fn assert_three_copies(pool: &Path, external_ranges: u64) {
    let files = pool_files(pool);
    assert_eq!(
        files.len() as u64,
        3 * external_ranges,
        "expected three copies of each sealed range below {}: {files:?}",
        pool.display()
    );
    let pairs: Vec<u64> = (0..4)
        .map(|pair| {
            slot_files(pool, pair * 2).len() as u64 + slot_files(pool, pair * 2 + 1).len() as u64
        })
        .collect();
    for (pair, count) in pairs.iter().enumerate() {
        assert!(
            *count <= external_ranges,
            "pair {pair} holds {count} copies for {external_ranges} ranges: {pairs:?}"
        );
    }
    assert!(
        pairs.iter().filter(|count| **count > 0).count() >= 3,
        "three copies must reach three distinct pairs: {pairs:?}"
    );
    for slot in nonempty_slots(pool) {
        assert!(
            !slot_files(pool, slot).is_empty(),
            "slot-{slot} reported empty"
        );
    }
}

/// Counts enabled replicas however the report shapes them: a count, a list of
/// enabled slots, or records carrying an `enabled` flag.
pub fn enabled_replicas(value: &Value) -> u64 {
    match value {
        Value::Array(items) => items
            .iter()
            .filter(|item| match item.get("enabled") {
                Some(flag) => flag.as_bool().unwrap_or(false),
                None => true,
            })
            .count() as u64,
        Value::Object(entries) => entries
            .values()
            .filter(|flag| flag.as_bool() == Some(true))
            .count() as u64,
        Value::Number(count) => count.as_u64().expect("replica count"),
        other => panic!("unexpected replicas report: {other}"),
    }
}

pub const POOL_STATUS_FIELDS: &[&str] = &[
    "store_id",
    "head",
    "external_through",
    "external_ranges",
    "external_bytes",
    "enabled",
    "available_mask",
    "replicas",
    "read_attempts",
    "verified_reads",
    "missing",
    "corrupt",
    "failovers",
    "read_bytes",
    "rejected_bytes",
    "created",
    "reused",
    "written_bytes",
    "readback_bytes",
];

pub const POOL_COUNTERS: &[&str] = &[
    "read_attempts",
    "verified_reads",
    "missing",
    "corrupt",
    "failovers",
    "read_bytes",
    "rejected_bytes",
    "created",
    "reused",
    "written_bytes",
    "readback_bytes",
];

pub fn assert_pool_status(state: &Value) {
    for field in POOL_STATUS_FIELDS {
        assert!(
            state.get(*field).is_some(),
            "pool status misses {field}: {state}"
        );
    }
    assert!(state["store_id"].is_array(), "{state}");
    assert!(state["enabled"].is_boolean(), "{state}");
    let mask = state["available_mask"]
        .as_u64()
        .unwrap_or_else(|| panic!("available_mask is not an integer: {state}"));
    assert!(
        mask <= u64::from(u8::MAX),
        "available_mask is not u8: {state}"
    );
    for counter in POOL_COUNTERS {
        assert!(
            state[counter].as_u64().is_some(),
            "{counter} is not a count: {state}"
        );
    }
}

pub fn assert_all_counters_zero(state: &Value) {
    for counter in POOL_COUNTERS {
        assert_eq!(
            state[*counter],
            json!(0),
            "{counter} did not reset: {state}"
        );
    }
}

pub struct SeededPool {
    pub root: PathBuf,
    pub pool: PathBuf,
    pub transactions: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
}

pub fn seed_document(index: u64) -> (String, String) {
    (
        format!("pool-doc-{index}"),
        format!("pool document {index}"),
    )
}

/// Commits a fixed history through a pool-attached server and waits until
/// every sealed range is external, then closes the server.
pub fn seed_pool(temp: &tempfile::TempDir, transactions: u64) -> SeededPool {
    let (root, _info) = init_store(temp);
    let pool = slot_pool(temp, "pool");
    let socket = temp.path().join("seed.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .partition(2, 0, 1)
            .tier_pool(&pool, Some(5), false),
    );
    assert_eq!(server.ready["tier_pool"], json!(true), "{}", server.ready);
    let mut client = Client::connect(&socket).expect("connect seed server");
    for index in 1..=transactions {
        let (entity, payload) = seed_document(index);
        let sequence = client.ok(commit(
            &format!("pool-{index}"),
            vec![put_at(&entity, index as i64, &payload)],
        ))["sequence"]
            .as_u64()
            .expect("commit sequence");
        assert_eq!(sequence, index);
    }
    wait(&mut client, json!({"op": "partitions"}), |state| {
        state["through"] == json!(transactions)
    });
    let state = wait(&mut client, json!({"op": "tier_pool"}), |state| {
        state["enabled"] == json!(true)
            && state["external_through"] == json!(transactions)
            && state["external_ranges"].as_u64().unwrap_or(0) >= 2
    });
    assert_pool_status(&state);
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    drop(client);

    let external_ranges = state["external_ranges"].as_u64().expect("ranges");
    assert_three_copies(&pool, external_ranges);
    SeededPool {
        root,
        pool,
        transactions,
        external_through: state["external_through"].as_u64().expect("through"),
        external_ranges,
        external_bytes: state["external_bytes"].as_u64().expect("bytes"),
    }
}

/// Every payload committed by `seed_pool`, in entity order.
pub fn expected_payloads(transactions: u64) -> Vec<(String, String)> {
    (1..=transactions).map(seed_document).collect()
}

/// Reads every seeded payload back through the operator point read.
pub fn assert_point_payloads(root: &Path, pool: &Path, transactions: u64) {
    for (entity, payload) in expected_payloads(transactions) {
        let version = pool_cli("point", root, pool, &[&entity]);
        assert_eq!(
            version["operation"]["payload"],
            json!(payload),
            "point read of {entity} disagrees: {version}"
        );
    }
}
