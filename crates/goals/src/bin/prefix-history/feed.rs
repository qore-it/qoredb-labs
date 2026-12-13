//! Publisher feeding: child commands, release, kill and cut evidence.

use crate::model::Intent;
use crate::publish::Command;
use crate::store::{self, Layout, Ledger, Stop, Workload};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct Cut {
    pub boundary: Value,
    pub signal: Option<i32>,
    pub ledger: Ledger,
    pub outbox: Option<Vec<u8>>,
    pub outbox_sha256: Option<String>,
    pub client_reply_at_cut: bool,
    pub client_files: Vec<String>,
    pub release: Option<Value>,
    pub staged: Value,
    pub detached: bool,
}

pub fn walk(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    if !dir.exists() {
        return Ok(out);
    }
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            out.extend(walk(&path)?);
        } else if path.is_file() {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

pub fn detach(dir: &Path, voter: usize) -> Result<bool> {
    let from = store::voter(dir, voter);
    if !from.exists() {
        return Ok(false);
    }
    store::ensure_dir(&dir.join("detached"))?;
    let to = dir.join(format!("detached/voter-{voter}"));
    if to.exists() {
        std::fs::remove_dir_all(&to)?;
    }
    std::fs::rename(&from, &to)?;
    Ok(true)
}

fn cut_ledger(journal: &[u8]) -> Result<Ledger> {
    let lines = journal
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>();
    let last: Value = serde_json::from_slice(lines.last().ok_or("empty journal")?)?;
    let mut ledger: Ledger = serde_json::from_value(last["ledger"].clone())?;
    ledger.journal_bytes = journal.len() as u64;
    ledger.journal_syncs = lines.len() as u64;
    ledger.syncs += ledger.journal_syncs;
    ledger.bytes += ledger.journal_bytes;
    ledger.writes += lines.len() as u64;
    Ok(ledger)
}

fn staged_choice_scan(dir: &Path) -> Result<Value> {
    let markers: Vec<_> = [7, 13]
        .into_iter()
        .flat_map(crate::model::client_tail)
        .map(|i| i.auth)
        .collect();
    let mut manifest = vec![];
    let mut files_scanned = 0u64;
    let mut bytes = 0u64;
    let mut found = false;
    for path in walk(dir)? {
        let content = std::fs::read(&path)?;
        manifest.push((path.strip_prefix(dir)?.to_path_buf(), sha256_hex(&content)));
        files_scanned += 1;
        bytes += content.len() as u64;
        for marker in &markers {
            if content
                .windows(marker.len())
                .any(|window| window == marker.as_bytes())
            {
                found = true;
            }
        }
    }
    Ok(json!({
        "files_scanned": files_scanned,
        "pre_ack_sha256":qoredb_goals::canonical::digest_of(&manifest)?,
        "bytes_scanned": bytes,
        "choice_input_found": found,
        "clean": !found,
    }))
}

pub fn cut(dir: &Path, pin: &str, layout: Layout, workload: Workload, stop: Stop) -> Result<Cut> {
    let mut child = Process::new(std::env::current_exe()?)
        .arg("publish")
        .arg(dir)
        .arg(pin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().ok_or("no publisher stdin")?;
    let mut stdout = BufReader::new(child.stdout.take().ok_or("no publisher stdout")?);
    let mut stderr = child.stderr.take().ok_or("no publisher stderr")?;

    let schedule = store::schedule(layout, workload.external());
    let target = store::target_wave(layout, workload.external());
    let mut intents = if workload.external() {
        crate::model::common()
    } else {
        crate::model::intents(workload)
    };
    let mut staged = json!({"applies":false});
    let mut boundary = None;
    let mut release = None;
    'waves: for (index, wave) in schedule.iter().enumerate() {
        let is_target = index == target;
        if workload.external() && is_target && stop != Stop::Prepared {
            if release.is_none() || !dir.join("client/ack.json").try_exists()? {
                return Err("client choice requested too soon".into());
            }
            intents = crate::model::intents(workload);
        }
        let members: Vec<Intent> = wave
            .iter()
            .filter_map(|position| intents.get(*position as usize - 1).cloned())
            .collect();
        let command = if is_target && stop == Stop::Prepared {
            let successor: Vec<Intent> = if workload.external() {
                Vec::new()
            } else {
                schedule
                    .get(index + 1)
                    .map(|next| {
                        next.iter()
                            .map(|position| intents[*position as usize - 1].clone())
                            .collect()
                    })
                    .unwrap_or_default()
            };
            Command {
                op: "prepare".to_string(),
                seq: index as u64,
                members: if workload.external() {
                    Vec::new()
                } else {
                    members
                },
                successor,
                release: false,
            }
        } else {
            Command {
                op: "wave".to_string(),
                seq: index as u64,
                members,
                successor: Vec::new(),
                release: workload.external() && wave.contains(&4),
            }
        };
        writeln!(stdin, "{}", serde_json::to_string(&command)?)?;
        stdin.flush()?;
        loop {
            let mut line = String::new();
            if stdout.read_line(&mut line)? == 0 {
                let mut message = String::new();
                stderr.read_to_string(&mut message)?;
                return Err(format!("publisher exited before the cut: {message}").into());
            }
            let event: Value = serde_json::from_str(&line)?;
            match event["event"].as_str() {
                Some("release") => {
                    let seq = event["seq"].as_u64().ok_or("release sequence")?;
                    let bytes =
                        store::read(&dir.join(format!("coordinator/release-{seq:02}.json")))?;
                    let msg: Value = serde_json::from_slice(&bytes)?;
                    if msg["through"] != 4 || msg["observation"]["detail"] != "read:hot=10" {
                        return Err("missing or incorrect client observation".into());
                    }
                    staged = staged_choice_scan(dir)?;
                    release = Some(msg);
                    store::ensure_dir(&dir.join("client"))?;
                    store::put(&dir.join(format!("client/observed-{seq:02}.json")), &bytes)?;
                    let ack = json!({
                        "schema": "qoredb-prefix/ack/v1",
                        "seq": seq,
                        "release_sha256": sha256_hex(&bytes),
                        "observed": true,
                    });
                    store::put(&dir.join("client/ack.json"), &serde_json::to_vec(&ack)?)?;
                }
                Some("boundary") => {
                    boundary = Some(event);
                    break 'waves;
                }
                Some("done") => break,
                _ => {}
            }
        }
    }
    let boundary = boundary.ok_or("publisher never reached a commanded boundary")?;
    child.kill()?;
    let status = child.wait()?;
    let signal = status.signal();
    if boundary["stop"] != json!(stop.name()) || signal != Some(9) {
        return Err(format!(
            "cut was {:?} by signal {signal:?}, expected 9",
            boundary["stop"]
        )
        .into());
    }

    let journal = store::read(&dir.join("coordinator/journal.jsonl"))?;
    let outbox = store::read_if(&dir.join("coordinator/reply.json"))?;
    let outbox_sha256 = outbox.as_ref().map(|bytes| sha256_hex(bytes));
    let client_reply_at_cut = dir.join("client/reply.json").exists();
    let client_files: Vec<String> = walk(&dir.join("client"))?
        .iter()
        .filter_map(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().to_string())
        })
        .collect();
    if workload.external() && staged["clean"] != true {
        return Err("future client input was serialized before the choice".into());
    }
    store::ensure_dir(&dir.join("quarantine"))?;
    if dir.join("coordinator").exists() {
        std::fs::rename(
            dir.join("coordinator"),
            dir.join("quarantine/coordinator-1"),
        )?;
    }
    let detached = detach(dir, 1)?;

    Ok(Cut {
        boundary,
        signal,
        ledger: cut_ledger(&journal)?,
        outbox,
        outbox_sha256,
        client_reply_at_cut,
        client_files,
        release,
        staged,
        detached,
    })
}
