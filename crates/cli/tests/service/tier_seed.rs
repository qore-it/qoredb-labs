//! Seeded external tier fixtures shared by the explicit-protection tests.
//!
//! The fixture runs a real `qoredb serve` with partitioning and an attached
//! tier, commits a fixed history and waits until every sealed range is
//! external. The resulting directory is what production operators repair.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::harness::*;
use crate::wire::*;

impl ServeSpec {
    pub fn mirror(mut self, directory: &Path, ms: Option<u64>, max_bytes: Option<u64>) -> Self {
        self.extra.push("--mirror-dir".into());
        self.extra.push(directory.as_os_str().to_owned());
        if let Some(ms) = ms {
            self.extra.push("--mirror-ms".into());
            self.extra.push(ms.to_string().into());
        }
        if let Some(max_bytes) = max_bytes {
            self.extra.push("--mirror-max-bytes".into());
            self.extra.push(max_bytes.to_string().into());
        }
        self
    }
}

pub fn cli(args: &[&str]) -> Value {
    stdout_json(&run_cli(args))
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

/// Content-addressed range object names in a tier or mirror directory.
pub fn range_objects(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("read {}: {error}", dir.display()))
        .map(|entry| {
            entry
                .expect("range entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| {
            name.strip_suffix(".qpk").is_some_and(|stem| {
                stem.len() == 64 && stem.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
        })
        .collect();
    names.sort();
    names
}

pub fn range_bytes(dir: &Path) -> u64 {
    range_objects(dir)
        .iter()
        .map(|name| {
            fs::metadata(dir.join(name))
                .unwrap_or_else(|error| panic!("stat {name}: {error}"))
                .len()
        })
        .sum()
}

pub struct SeededTier {
    pub root: PathBuf,
    pub tier: PathBuf,
    pub info: Value,
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
}

pub fn seed_tier(temp: &tempfile::TempDir, transactions: u64) -> SeededTier {
    let (root, info) = init_store(temp);
    let tier = temp.path().join("tier");
    fs::create_dir(&tier).expect("create tier directory");
    let socket = temp.path().join("seed.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket).partition(2, 0, 1).tier(
        &tier,
        Some(5),
        false,
    ));
    let mut client = Client::connect(&socket).expect("connect seed server");
    for i in 1..=transactions {
        let entity = format!("seed-doc-{i}");
        let payload = format!("seeded document {i}");
        let sequence = client.ok(commit(
            &format!("seed-{i}"),
            vec![put_at(&entity, i as i64, &payload)],
        ))["sequence"]
            .as_u64()
            .expect("commit sequence");
        assert_eq!(sequence, i);
    }
    wait(&mut client, json!({"op":"partitions"}), |state| {
        state["through"] == json!(transactions)
    });
    wait(&mut client, json!({"op":"tier"}), |state| {
        state["pending"] == false && state["sealed_through"] == state["through"]
    });
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    drop(client);

    let durable = cli(&[
        "status",
        root.to_str().unwrap(),
        "--tier",
        "--tier-dir",
        tier.to_str().unwrap(),
    ]);
    assert_eq!(durable["through"], json!(transactions), "{durable}");
    assert_eq!(durable["sealed_through"], json!(transactions), "{durable}");
    let external_ranges = durable["partitions"].as_u64().expect("tier partitions");
    assert!(
        external_ranges >= 2,
        "fixture needs several ranges: {durable}"
    );
    assert_eq!(
        range_objects(&tier).len(),
        external_ranges as usize,
        "catalog and tier directory disagree: {durable}"
    );
    let external_bytes = range_bytes(&tier);
    SeededTier {
        root,
        tier,
        info,
        head: durable["head"].as_u64().expect("head"),
        external_through: durable["through"].as_u64().expect("tier through"),
        external_ranges,
        external_bytes,
    }
}
