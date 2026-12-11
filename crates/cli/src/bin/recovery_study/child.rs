//! Child process that owns a fresh store, commits the matched workload, and
//! either exits after a clean drop or is killed while still holding the writer.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::Instant;

use qoredb::{CompressionPolicy, RecoveryMode, Store, StoreOptions};
use serde_json::{Value, json};

use super::report::percentiles_ns;
use super::workload::Spec;
use super::{Result, mode_name, parse_mode};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Behavior {
    Clean,
    Kill,
    Staging,
}

impl Behavior {
    pub fn name(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::Kill => "kill",
            Self::Staging => "staging",
        }
    }

    pub fn parse(raw: &str) -> Result<Self> {
        match raw {
            "clean" => Ok(Self::Clean),
            "kill" => Ok(Self::Kill),
            "staging" => Ok(Self::Staging),
            other => Err(format!("unknown child behavior {other:?}")),
        }
    }
}

pub fn run(args: &[String]) -> i32 {
    match run_inner(args) {
        Ok(()) => 0,
        Err(message) => {
            let _ = writeln!(std::io::stderr(), "child error: {message}");
            1
        }
    }
}

fn run_inner(args: &[String]) -> Result<()> {
    if args.len() != 7 {
        return Err(format!(
            "child expects ROOT MODE BEHAVIOR LOGICAL_BYTES BATCHES ENTITIES SEED, got {}",
            args.len()
        ));
    }
    let root = Path::new(&args[0]);
    let mode = parse_mode(&args[1])?;
    let behavior = Behavior::parse(&args[2])?;
    let spec = Spec::from_logical(
        parse(&args[3], "logical bytes")?,
        parse(&args[4], "batches")?,
        parse(&args[5], "entities")?,
        parse(&args[6], "seed")?,
    )?;
    if fs::symlink_metadata(root).is_ok() {
        return Err(format!(
            "refusing existing root {}; this study only creates fresh stores",
            root.display()
        ));
    }
    let options = StoreOptions::default();
    let mut store = Store::create_with_recovery(root, options, mode)
        .map_err(|error| format!("cannot create fresh store: {error}"))?;
    let write_ns = commit_workload(&mut store, &spec)?;
    let head = store
        .info()
        .map_err(|error| format!("child info: {error}"))?
        .head;
    let proc_io = read_self_io();

    if behavior == Behavior::Staging {
        drop(store);
        return staging_handoff(root, mode, &spec, head, &write_ns, proc_io, options);
    }

    let handshake = json!({
        "phase": if behavior == Behavior::Clean { "committed_clean" } else { "committed_kill" },
        "mode": mode_name(mode),
        "behavior": behavior.name(),
        "head": head,
        "events": head,
        "batch_count": spec.batch_count,
        "write_ns": write_ns,
        "proc_io": proc_io,
        "fault_window": if behavior == Behavior::Kill {
            json!({
                "commits_durable_before_handoff": spec.batch_count,
                "final_commit_sequence": spec.batch_count,
                "last_ack": "receipt returned after Store::commit returned",
                "final_receipt_observed_before_handoff": true,
                "handshake_after_final_receipt": true,
                "clean_drop_since_last_commit": false,
                "clean_reopen_since_last_commit": false,
                "writer_held_at_handoff": true,
                "handoff": "stdout line flushed after the final commit receipt; parent sends SIGKILL"
            })
        } else {
            json!({
                "clean_drop_after_last_commit": true,
                "writer_held_at_handoff": true,
                "handoff": "stdout line flushed; child then drops the store and exits"
            })
        },
    });
    write_handshake(&handshake)?;

    match behavior {
        Behavior::Clean => {
            drop(store);
            Ok(())
        }
        Behavior::Kill => loop {
            std::thread::park();
        },
        Behavior::Staging => unreachable!(),
    }
}

fn commit_workload(store: &mut Store, spec: &Spec) -> Result<Value> {
    let mut samples = Vec::with_capacity(spec.batch_count as usize);
    for sequence in 1..=spec.batch_count {
        let request = spec.request(sequence)?;
        let started = Instant::now();
        let receipt = store
            .commit(&request)
            .map_err(|error| format!("commit {sequence}: {error}"))?;
        samples.push(started.elapsed().as_nanos().min(u64::MAX as u128) as u64);
        if receipt.sequence != sequence || receipt.events != 1 {
            return Err(format!(
                "commit {sequence} receipt sequence {} events {}",
                receipt.sequence, receipt.events
            ));
        }
    }
    Ok(percentiles_ns(&samples))
}

fn staging_handoff(
    root: &Path,
    mode: RecoveryMode,
    spec: &Spec,
    head: u64,
    write_ns: &Value,
    proc_io: Value,
    options: StoreOptions,
) -> Result<()> {
    // A clean drop writes a valid allocator snapshot. Reopening loads it, then
    // the staged write is held inside the transaction before commit. A SIGKILL
    // here leaves the fresh snapshot valid, so recovery must not run a full
    // repair. This is the explicit negative control for the backend nuance.
    let mut store = Store::open_without_full_repair(root, options).map_err(|error| {
        format!(
            "staging clean reopen required a full repair, so the fresh-prefix snapshot was not valid: {error}"
        )
    })?;
    let staged = spec.staging_request();
    let handshake = json!({
        "phase": "staging_ready",
        "mode": mode_name(mode),
        "behavior": "staging",
        "head": head,
        "events": head,
        "batch_count": spec.batch_count,
        "staged_request_id": staged.request_id,
        "write_ns": write_ns,
        "proc_io": proc_io,
        "fault_window": {
            "prefix_commits_durable": spec.batch_count,
            "prefix_reopen_head": head,
            "staged_sequence": head.saturating_add(1),
            "clean_drop_after_prefix": true,
            "clean_reopen_before_staging": true,
            "staged_write_in_progress": true,
            "committed_after_reopen": false,
            "writer_held_at_handoff": true,
            "handoff": "stdout line flushed from inside the staged transaction; parent sends SIGKILL before commit"
        }
    });
    let policy = BlockingPolicy {
        handshake: serde_json::to_string(&handshake)
            .map_err(|error| format!("encode staging handshake: {error}"))?,
    };
    let result = store.commit_with_policy(&staged, &policy);
    Err(format!(
        "staging commit unexpectedly returned before the blocking handoff: {result:?}"
    ))
}

struct BlockingPolicy {
    handshake: String,
}

impl CompressionPolicy for BlockingPolicy {
    fn try_compress(&self, _plain: &[u8]) -> bool {
        let _ = write_handshake_str(&self.handshake);
        loop {
            std::thread::park();
        }
    }
}

fn write_handshake(value: &Value) -> Result<()> {
    let text =
        serde_json::to_string(value).map_err(|error| format!("encode handshake: {error}"))?;
    write_handshake_str(&text).map_err(|error| format!("write handshake: {error}"))
}

fn write_handshake_str(text: &str) -> std::io::Result<()> {
    let mut out = std::io::stdout();
    out.write_all(text.as_bytes())?;
    out.write_all(b"\n")?;
    out.flush()
}

fn read_self_io() -> Value {
    let Ok(raw) = fs::read_to_string("/proc/self/io") else {
        return Value::Null;
    };
    let mut value = serde_json::Map::new();
    for line in raw.lines() {
        let Some((name, number)) = line.split_once(':') else {
            continue;
        };
        if let Ok(number) = number.trim().parse::<u64>() {
            value.insert(name.to_string(), json!(number));
        }
    }
    value.insert(
        "scope".into(),
        json!(
            "self process counters from /proc/self/io; not device bytes and affected by page cache"
        ),
    );
    Value::Object(value)
}

fn parse<T: std::str::FromStr>(raw: &str, label: &str) -> Result<T> {
    raw.parse::<T>()
        .map_err(|_| format!("child: invalid {label} {raw:?}"))
}
