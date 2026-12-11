//! Child handoff and observed reopen helpers.

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use qoredb::{RecoveryMode, Store, StoreOptions};
use serde_json::{Value, json};

use super::child::Behavior;
use super::root::AUTHORITY_FILE;
use super::workload::Spec;
use super::{Result, mode_name};

pub struct ChildOutcome {
    pub handshake: Value,
    pub handshake_ms: u64,
    pub kill_latency_us: u64,
    pub exit_success: bool,
    pub exit_signal: Option<i32>,
    pub stderr: String,
}

pub fn execute(
    executable: &Path,
    root: &Path,
    mode: RecoveryMode,
    behavior: Behavior,
    spec: &Spec,
    timeout_ms: u64,
) -> Result<ChildOutcome> {
    let mode_arg = match mode {
        RecoveryMode::Scan => "scan",
        RecoveryMode::AllocatorSnapshot => "allocator-snapshot",
    };
    let mut command = Command::new(executable);
    command
        .arg("--child")
        .arg(root)
        .arg(mode_arg)
        .arg(behavior.name())
        .arg(spec.logical_bytes.to_string())
        .arg(spec.batch_count.to_string())
        .arg(spec.entities.to_string())
        .arg(spec.seed.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| {
        format!(
            "cannot spawn child {} (exists now: {}): {error}",
            executable.display(),
            executable.exists()
        )
    })?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "child stdout was not piped".to_string())?;
    let (sender, receiver) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut line = String::new();
        let result = BufReader::new(stdout).read_line(&mut line);
        let _ = sender.send(result.map(|_| line));
    });

    let started = Instant::now();
    let line = match receiver.recv_timeout(Duration::from_millis(timeout_ms)) {
        Ok(Ok(line)) => line,
        Ok(Err(error)) => {
            let status = wait_bounded(&mut child, timeout_ms);
            let stderr = drain_stderr(&mut child);
            let _ = reader.join();
            return Err(format!(
                "child handshake read failed: {error}; status {status:?}; stderr {stderr}"
            ));
        }
        Err(_) => {
            let _ = child.kill();
            let status = wait_bounded(&mut child, 10_000);
            let stderr = drain_stderr(&mut child);
            let _ = reader.join();
            return Err(format!(
                "child handshake exceeded {timeout_ms} ms; status {status:?}; stderr {stderr}"
            ));
        }
    };
    let handshake_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
    if line.trim().is_empty() {
        let status = wait_bounded(&mut child, timeout_ms);
        let stderr = drain_stderr(&mut child);
        let _ = reader.join();
        return Err(format!(
            "child exited before a handshake; status {status:?}; stderr {stderr}"
        ));
    }
    let handshake: Value = serde_json::from_str(&line)
        .map_err(|error| format!("child handshake was not JSON: {error}: {line:?}"))?;
    validate_handshake(&handshake, mode, behavior, spec)?;

    let kill_started = Instant::now();
    let status = match behavior {
        Behavior::Clean => wait_bounded(&mut child, timeout_ms),
        Behavior::Kill | Behavior::Staging => {
            child
                .kill()
                .map_err(|error| format!("cannot SIGKILL child: {error}"))?;
            wait_bounded(&mut child, timeout_ms)
        }
    }?;
    let kill_latency_us = kill_started.elapsed().as_micros().min(u64::MAX as u128) as u64;
    let stderr = drain_stderr(&mut child);
    let _ = reader.join();

    let exit_success = status.success();
    let exit_signal = status.signal();
    match behavior {
        Behavior::Clean => {
            if !exit_success {
                return Err(format!(
                    "clean child did not exit successfully: {status:?}; stderr {stderr}"
                ));
            }
        }
        Behavior::Kill | Behavior::Staging => {
            if exit_signal != Some(9) {
                return Err(format!(
                    "child handoff was not SIGKILL: {status:?}; stderr {stderr}"
                ));
            }
        }
    }
    Ok(ChildOutcome {
        handshake,
        handshake_ms,
        kill_latency_us,
        exit_success,
        exit_signal,
        stderr,
    })
}

fn validate_handshake(
    handshake: &Value,
    mode: RecoveryMode,
    behavior: Behavior,
    spec: &Spec,
) -> Result<()> {
    let expected_phase = match behavior {
        Behavior::Clean => "committed_clean",
        Behavior::Kill => "committed_kill",
        Behavior::Staging => "staging_ready",
    };
    if handshake["phase"] != expected_phase {
        return Err(format!(
            "child phase {:?} != {expected_phase}",
            handshake["phase"]
        ));
    }
    if handshake["mode"] != mode_name(mode) || handshake["behavior"] != behavior.name() {
        return Err(format!(
            "child identity mode {:?} behavior {:?}",
            handshake["mode"], handshake["behavior"]
        ));
    }
    if handshake["head"] != spec.batch_count || handshake["events"] != spec.batch_count {
        return Err(format!(
            "child head/events {:?}/{:?} != {}",
            handshake["head"], handshake["events"], spec.batch_count
        ));
    }
    Ok(())
}

fn wait_bounded(child: &mut Child, timeout_ms: u64) -> Result<ExitStatus> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        if let Some(status) = child
            .try_wait()
            .map_err(|error| format!("wait child: {error}"))?
        {
            return Ok(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            return Err(format!("child did not exit within {timeout_ms} ms"));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn drain_stderr(child: &mut Child) -> String {
    let Some(mut stderr) = child.stderr.take() else {
        return String::new();
    };
    let mut text = String::new();
    let _ = stderr.read_to_string(&mut text);
    text
}

pub fn reopen(root: &Path, options: StoreOptions) -> Result<(Store, Value)> {
    let (store, observation) =
        Store::open_observed(root, options).map_err(|error| format!("observed reopen: {error}"))?;
    let total = observation
        .backend_open_ns
        .saturating_add(observation.schema_check_ns);
    Ok((
        store,
        json!({
            "backend_open_ns": observation.backend_open_ns,
            "schema_check_ns": observation.schema_check_ns,
            "full_repair_callbacks": observation.full_repair_callbacks,
            "backend_plus_schema_ns": total,
            "note": "backend_open_ns times the pinned backend open, including any repair it performs; schema_check_ns times the QoreDB schema/head inspection. full_repair_callbacks counts backend full-repair progress callbacks, not repaired pages.",
        }),
    ))
}

pub fn file_stats(root: &Path) -> Result<Value> {
    let path = root.join(AUTHORITY_FILE);
    let meta =
        fs::symlink_metadata(&path).map_err(|error| format!("stat {}: {error}", path.display()))?;
    if !meta.file_type().is_file() {
        return Err(format!("{} is not a regular file", path.display()));
    }
    let allocated = meta.blocks().saturating_mul(512);
    Ok(json!({
        "file_len_bytes": meta.len(),
        "file_allocated_bytes": allocated,
        "file_blocks": meta.blocks(),
        "note": "file_len is the authority file length; allocated is st_blocks * 512. Neither is logical payload bytes, engine frame bytes, or a capacity claim. Sparse and filesystem allocation effects apply.",
    }))
}
