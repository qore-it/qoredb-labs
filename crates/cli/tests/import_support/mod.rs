#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::common::*;

pub fn sha_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn run_import_at(store: &Path, manifest: &Path, cursor: &Path, extra: &[&str]) -> Output {
    let mut args = vec![
        "import".to_string(),
        store.to_string_lossy().into_owned(),
        manifest.to_string_lossy().into_owned(),
        cursor.to_string_lossy().into_owned(),
    ];
    args.extend(extra.iter().map(|value| value.to_string()));
    qoredb().args(&args).output().expect("run qoredb import")
}

pub struct Fixture {
    pub temp: tempfile::TempDir,
    pub store: PathBuf,
    pub source: PathBuf,
    pub cursor: PathBuf,
    pub manifest: PathBuf,
}

impl Fixture {
    pub fn new() -> Self {
        let temp = tempfile::tempdir().expect("tempdir");
        let store = temp.path().join("store");
        assert_ok(&run(&["init", path_str(&store)]));
        let source = temp.path().join("source");
        fs::create_dir(&source).expect("source directory");
        let cursor = temp.path().join("cursor");
        let manifest = source.join("manifest.json");
        Self {
            temp,
            store,
            source,
            cursor,
            manifest,
        }
    }

    pub fn chunk(&self, name: &str, body: &str) -> Value {
        let path = self.source.join(name);
        fs::write(&path, body).expect("write chunk");
        let bytes = fs::read(&path).expect("read chunk");
        json!({
            "file": name,
            "bytes": bytes.len(),
            "sha256": sha_hex(&bytes),
        })
    }

    pub fn chunk_without_source(&self, name: &str, body: &str) -> Value {
        let bytes = body.as_bytes();
        json!({
            "file": name,
            "bytes": bytes.len(),
            "sha256": sha_hex(bytes),
        })
    }

    pub fn manifest(&self, namespace: &str, chunks: &[Value]) {
        self.manifest_raw(&json!({
            "schema": "qoredb.import/v1",
            "namespace": namespace,
            "chunks": chunks,
        }));
    }

    pub fn manifest_raw(&self, value: &Value) {
        fs::write(
            &self.manifest,
            serde_json::to_vec(value).expect("manifest JSON"),
        )
        .expect("write manifest");
    }

    pub fn import(&self, extra: &[&str]) -> Output {
        run_import_at(&self.store, &self.manifest, &self.cursor, extra)
    }

    pub fn status(&self) -> Value {
        stdout_json(&run(&["status", path_str(&self.store)]))
    }

    pub fn cursor_json(&self) -> Option<Value> {
        fs::read(self.cursor_file())
            .ok()
            .map(|bytes| serde_json::from_slice(&bytes).expect("cursor JSON"))
    }

    pub fn cursor_file(&self) -> PathBuf {
        self.cursor.join("cursor.json")
    }

    pub fn checkpoint_bytes(&self) -> Vec<u8> {
        fs::read(self.cursor_file()).expect("read cursor")
    }

    pub fn restore_cursor(&self, bytes: &[u8]) {
        fs::write(self.cursor_file(), bytes).expect("restore cursor");
    }

    pub fn owned_temp_names(&self) -> Vec<String> {
        fs::read_dir(&self.cursor)
            .map(|entries| {
                entries
                    .map(|entry| {
                        entry
                            .expect("entry")
                            .file_name()
                            .to_string_lossy()
                            .into_owned()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

pub fn unique_lines(count: usize) -> String {
    let mut body = String::with_capacity(count * 96);
    for index in 0..count {
        body.push_str(&format!(
            "{{\"mutations\":[{{\"entity\":\"e{index}\",\"operation\":{{\"kind\":\"put\",\"payload\":\"v{index}\"}}}}]}}\n"
        ));
    }
    body
}

pub fn feed_ids(store: &Path) -> Vec<String> {
    let feed = stdout_json(&run(&["feed", path_str(store), "--envelope"]));
    feed["items"]
        .as_array()
        .expect("feed items")
        .iter()
        .map(|item| item["request_id"].as_str().expect("request id").to_string())
        .collect()
}

pub fn assert_spools_cleaned(fixture: &Fixture) {
    assert_no_spools(&fixture.cursor);
}

pub fn assert_no_spools(directory: &Path) {
    let names: Vec<String> = fs::read_dir(directory)
        .map(|entries| {
            entries
                .map(|entry| {
                    entry
                        .expect("entry")
                        .file_name()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect()
        })
        .unwrap_or_default();
    assert!(
        !names
            .iter()
            .any(|name| name.starts_with("qoredb-import-spool-")),
        "spool files remain: {names:?}"
    );
}

/// A compact manifest for metadata-only cap tests; it never creates chunk files.
pub fn metadata_manifest(namespace: &str, count: usize, bytes: u64) -> String {
    use std::fmt::Write as _;
    let mut body = String::with_capacity(count * 96 + 128);
    body.push_str("{\"schema\":\"qoredb.import/v1\",\"namespace\":\"");
    body.push_str(namespace);
    body.push_str("\",\"chunks\":[");
    let digest = "0".repeat(64);
    for index in 0..count {
        if index > 0 {
            body.push(',');
        }
        let _ = write!(
            body,
            "{{\"file\":\"c{index}.ndjson\",\"bytes\":{bytes},\"sha256\":\"{digest}\"}}"
        );
    }
    body.push_str("]}");
    body
}

pub fn command_with_output() -> Command {
    qoredb()
}
