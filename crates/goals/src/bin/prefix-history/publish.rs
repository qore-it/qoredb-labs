//! First coordinator: prepare, vote, install and stop at a commanded boundary.

use crate::format::{self, Frame};
use crate::model::{self, Entry, Intent, Reply, Root};
use crate::store::{self, Case, Cat, Ledger, Stop, VOTERS};
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::path::Path;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Command {
    pub op: String,
    pub seq: u64,
    pub members: Vec<Intent>,
    #[serde(default)]
    pub successor: Vec<Intent>,
    #[serde(default)]
    pub release: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Candidate {
    pub schema: String,
    pub generation: u64,
    pub parent: String,
    pub parent_state: String,
    pub positions: Vec<u64>,
    pub planned: Vec<u64>,
    pub members: Vec<Intent>,
    pub entries: Vec<Entry>,
    pub state: String,
    pub feed: String,
    pub choice: String,
    pub provisional: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Successor {
    pub schema: String,
    pub parent_state: String,
    pub parent_feed: String,
    pub positions: Vec<u64>,
    pub members: Vec<Intent>,
    pub entries: Vec<Entry>,
    pub state: String,
}

pub fn journal(dir: &Path, ledger: &mut Ledger, event: &str, extra: Value) -> Result<()> {
    let line = json!({"event": event, "ledger": ledger, "extra": extra});
    let mut bytes = serde_json::to_vec(&line)?;
    bytes.push(b'\n');
    let io = store::append(&dir.join("coordinator/journal.jsonl"), &bytes)?;
    ledger.journal_bytes += io.bytes;
    ledger.journal_syncs += io.syncs;
    Ok(())
}

fn prepare(
    dir: &Path,
    case: &Case,
    root: &Root,
    prev: &str,
    generation: u64,
    command: &Command,
    ledger: &mut Ledger,
) -> Result<()> {
    store::ensure_dir(&dir.join("prepared"))?;
    let view = if root.through == 0 {
        format::StateView::of(root)
    } else {
        format::read_state(dir, ledger)?
    };
    let hot = *view.values.get("hot").unwrap_or(&0);
    let read = json!({"schema": "qoredb-prefix/private-read/v1", "key": "hot", "value": hot, "through": view.through});
    let io = store::put(
        &dir.join("prepared/private-read.json"),
        &serde_json::to_vec(&read)?,
    )?;
    ledger.add(Cat::PrivateRead, io);

    let mut candidate_root = root.clone();
    let entries = if command.members.is_empty() {
        Vec::new()
    } else {
        candidate_root.commit(&command.members)
    };
    let planned: Vec<u64> = if command.members.is_empty() {
        store::schedule(case.layout, case.external)[store::target_wave(case.layout, case.external)]
            .clone()
    } else {
        command
            .members
            .iter()
            .map(|intent| intent.position)
            .collect()
    };
    let candidate = Candidate {
        schema: "qoredb-prefix/candidate/v1".to_string(),
        generation: generation + 1,
        parent: prev.to_string(),
        parent_state: root.state_sha256(),
        positions: command
            .members
            .iter()
            .map(|intent| intent.position)
            .collect(),
        planned,
        members: command.members.clone(),
        entries,
        state: candidate_root.state_sha256(),
        feed: candidate_root.feed_sha256(),
        choice: if command.members.is_empty() {
            "pending-client".to_string()
        } else {
            "known".to_string()
        },
        provisional: true,
    };
    ledger.add(
        Cat::Candidate,
        store::put(
            &dir.join(format!("prepared/candidate-{:03}.json", generation + 1)),
            &serde_json::to_vec(&candidate)?,
        )?,
    );

    if !command.successor.is_empty() {
        let mut successor_root = candidate_root.clone();
        let entries = successor_root.commit(&command.successor);
        let successor = Successor {
            schema: "qoredb-prefix/successor/v1".to_string(),
            parent_state: candidate_root.state_sha256(),
            parent_feed: candidate_root.feed_sha256(),
            positions: command
                .successor
                .iter()
                .map(|intent| intent.position)
                .collect(),
            members: command.successor.clone(),
            entries,
            state: successor_root.state_sha256(),
        };
        ledger.add(
            Cat::Candidate,
            store::put(
                &dir.join(format!("prepared/successor-{:03}.json", generation + 1)),
                &serde_json::to_vec(&successor)?,
            )?,
        );
    }
    Ok(())
}

fn boundary(out: &mut impl Write, stop: Stop) -> Result<()> {
    writeln!(out, "{}", json!({"event": "boundary", "stop": stop.name()}))?;
    out.flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Err(format!(
        "publisher crossed the {} boundary without being cut",
        stop.name()
    )
    .into())
}

fn reply_of(root: &Root) -> Result<Reply> {
    let request = root
        .ops
        .iter()
        .find(|v| v.id == model::REPLY_INTENT)
        .ok_or("no reply request")?;
    Ok(root.retry(request)?)
}

/// Consume ordered commands from the parent's pipe.
pub fn child(dir: &Path, pin: &str) -> Result<()> {
    let case = store::load_case(dir)?;
    if store::case_digest(dir)? != pin {
        return Err("case binding changed".into());
    }
    store::ensure_dir(&dir.join("coordinator"))?;
    store::lock(&dir.join("coordinator/writer.lock"), "publisher")?;
    let base_bytes = store::read(&dir.join("base/root.json"))?;
    if sha256_hex(&base_bytes) != case.base_sha256 {
        return Err("base root does not match its binding".into());
    }
    let base: model::BaseFile = serde_json::from_slice(&base_bytes)?;
    if base.root.through != 0 || !base.root.feed.is_empty() {
        return Err("the rooted base is not a stable empty prefix".into());
    }
    let schedule = store::schedule(case.layout, case.external);
    let target = store::target_wave(case.layout, case.external);
    let mut root = base.root;
    let mut prev = case.base_sha256.clone();
    let mut generation = 0u64;
    let mut ledger = Ledger::default();
    let mut wave = 0usize;
    let stdin = io::stdin();
    let lines = stdin.lock().lines();
    let mut out = io::stdout();

    for line in lines {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let command: Command = serde_json::from_str(&line)?;
        let is_target = wave == target;
        if command.seq != wave as u64 || wave >= schedule.len() {
            return Err("wrong wave identity".into());
        }
        let skeleton = command.op == "prepare" && case.external;
        if (skeleton && !command.members.is_empty())
            || (!skeleton
                && command
                    .members
                    .iter()
                    .map(|v| v.position)
                    .ne(schedule[wave].iter().copied()))
        {
            return Err("wave membership mismatch".into());
        }
        let key = if case.external && is_target {
            model::CLIENT_KEY
        } else {
            model::SERVER_KEY
        };
        crate::guard::admit_all(&command.members, &[key])?;
        if command.release != (case.external && schedule[wave].contains(&4)) {
            return Err("wrong client release".into());
        }
        if command.op == "prepare" {
            if !is_target {
                return Err("preparation is only cut at the continuation wave".into());
            }
            prepare(dir, &case, &root, &prev, generation, &command, &mut ledger)?;
            journal(
                dir,
                &mut ledger,
                "prepared",
                json!({"wave": command.seq, "planned": schedule[wave]}),
            )?;
            return boundary(&mut out, Stop::Prepared);
        }
        if command.op != "wave" {
            return Err(format!("unknown command {}", command.op).into());
        }
        if case.external && is_target && !dir.join("client/ack.json").exists() {
            return Err("client continuation arrived without a prior ACK".into());
        }
        generation += 1;
        let mut next = root.clone();
        let entries = next.commit(&command.members);
        let frame = Frame::seal(
            case.layout,
            generation,
            &prev,
            command.members.clone(),
            entries,
            &next,
        );
        let stop = is_target.then_some(case.stop);
        let votes = match stop {
            Some(Stop::Minority) => 1,
            Some(Stop::Chosen | Stop::Installed | Stop::Reply) => 2,
            _ => VOTERS,
        };
        format::write_frame(dir, case.layout, &frame, Some(&next), votes, &mut ledger)?;
        journal(
            dir,
            &mut ledger,
            "voted",
            json!({"wave": command.seq, "votes": votes}),
        )?;
        if stop == Some(Stop::Minority) {
            return boundary(&mut out, Stop::Minority);
        }
        if stop == Some(Stop::Chosen) {
            return boundary(&mut out, Stop::Chosen);
        }
        format::install(dir, case.layout, &frame, Some(&next), &mut ledger)?;
        journal(
            dir,
            &mut ledger,
            "installed",
            json!({"wave": command.seq, "through": frame.coverage}),
        )?;
        if stop == Some(Stop::Installed) {
            return boundary(&mut out, Stop::Installed);
        }
        if command.release {
            let observation = next
                .answer(model::RELEASE_INTENT)
                .ok_or("release requires an observed position")?;
            let release = json!({
                "schema": "qoredb-prefix/release/v1",
                "seq": command.seq,
                "through": frame.coverage,
                "feed_sha256": frame.feed,
                "observation": {"intent": observation.id, "position": observation.position, "detail": observation.detail}
            });
            store::ensure_dir(&dir.join("coordinator"))?;
            let io = store::put(
                &dir.join(format!("coordinator/release-{:02}.json", command.seq)),
                &serde_json::to_vec(&release)?,
            )?;
            ledger.add(Cat::Manifest, io);
            journal(
                dir,
                &mut ledger,
                "release",
                json!({"wave": command.seq, "through": frame.coverage}),
            )?;
            writeln!(out, "{}", json!({"event": "release", "seq": command.seq}))?;
            out.flush()?;
        }
        if stop == Some(Stop::Reply) {
            let reply = reply_of(&next)?;
            let io = store::put(
                &dir.join("coordinator/reply.json"),
                &serde_json::to_vec(&reply)?,
            )?;
            ledger.add(Cat::Manifest, io);
            journal(
                dir,
                &mut ledger,
                "reply",
                json!({"wave": command.seq, "unconfirmed": true}),
            )?;
            return boundary(&mut out, Stop::Reply);
        }
        prev = frame.digest.clone();
        root = next;
        wave += 1;
        writeln!(out, "{}", json!({"event": "done", "seq": command.seq}))?;
        out.flush()?;
    }
    Err("publisher reached end of input without a commanded cut".into())
}
