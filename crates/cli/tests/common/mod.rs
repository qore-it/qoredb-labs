#![allow(dead_code)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

pub fn qoredb() -> Command {
    Command::new(env!("CARGO_BIN_EXE_qoredb"))
}

pub fn run(args: &[&str]) -> Output {
    qoredb().args(args).output().expect("run qoredb")
}

pub fn stdout_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "stdout was not one JSON value: {error}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

pub fn stdout_lines(output: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("stdout line JSON"))
        .collect()
}

pub fn assert_ok(output: &Output) {
    assert!(
        output.status.success(),
        "command failed: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}

pub fn path_str(path: &Path) -> &str {
    path.to_str().expect("utf-8 path")
}

pub fn write_input(path: &Path, body: &str) {
    fs::write(path, body).expect("write ndjson input");
}

pub const TWO_TRANSACTIONS: &str = concat!(
    "{\"request_id\":\"tx-1\",\"mutations\":[",
    "{\"entity\":\"a\",\"event_time\":1,\"operation\":{\"kind\":\"put\",\"payload\":\"one\"}},",
    "{\"entity\":\"b\",\"operation\":{\"kind\":\"put\",\"payload\":\"two\"}}]}\n",
    "{\"request_id\":\"tx-2\",\"mutations\":[",
    "{\"entity\":\"a\",\"event_time\":2,\"operation\":{\"kind\":\"put\",\"payload\":\"three\"}}]}\n",
);

pub fn initialized_store() -> (tempfile::TempDir, String) {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("store");
    let output = run(&["init", path_str(&root)]);
    assert_ok(&output);
    let info = stdout_json(&output);
    assert_eq!(info["info"]["events"], 0);
    (temp, path_str(&root).to_string())
}

pub fn hex_store_id(value: &Value) -> String {
    value
        .as_array()
        .expect("StoreId serializes as a byte array")
        .iter()
        .map(|byte| format!("{:02x}", byte.as_u64().expect("byte")))
        .collect()
}
