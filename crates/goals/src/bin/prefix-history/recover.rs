//! Second coordinator: recover from surviving authority and complete the prefix.

use crate::format::{self, AcceptedFrame};
use crate::guard;
use crate::model::{self, Intent, Root};
use crate::publish::{Candidate, Successor};
use crate::store::{self, Case, Cat, Ledger, VOTERS};
use qoredb_goals::canonical::{canonical_json, sha256_hex};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io;
use std::path::Path;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Choice {
    pub chain: Vec<Intent>,
}

fn read_choice(dir: &Path) -> Result<Choice> {
    if !dir.join("client/ack.json").exists() {
        return Err("client input arrived without a prior ACK".into());
    }
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    if line.trim().is_empty() {
        return Err("expected a client continuation on stdin".into());
    }
    Ok(serde_json::from_str(&line)?)
}

fn tail_intents(dir: &Path, case: &Case, root: &Root, ledger: &mut Ledger) -> Result<Vec<Intent>> {
    if root.through == model::POSITIONS {
        return Ok(vec![]);
    }
    let submitted = if case.external {
        if root.through < 4 {
            return Err("client continuation before the observed position was final".into());
        }
        let choice = read_choice(dir)?;
        guard::admit_all(&choice.chain, &[model::CLIENT_KEY])?;
        choice.chain
    } else {
        let bytes = store::read_counted(&dir.join("program/submission.json"), ledger)?;
        if case.program_sha256.as_ref() != Some(&sha256_hex(&bytes)) {
            return Err("wrong submitted program".into());
        }
        let intents: Vec<Intent> = serde_json::from_slice(&bytes)?;
        guard::admit_all(&intents, &[model::SERVER_KEY])?;
        intents
    };
    let start = if case.external { 4 } else { 0 };
    if submitted.len() != model::POSITIONS as usize - start
        || submitted.iter().enumerate().any(|(i, v)| {
            v.position as usize != start + i + 1
                || root.ops.get(start + i).is_some_and(|stored| stored != v)
        })
    {
        return Err("retry disagrees with recovered submission".into());
    }
    let tail: Vec<Intent> = submitted
        .into_iter()
        .filter(|intent| intent.position > root.through)
        .collect();
    for (index, intent) in tail.iter().enumerate() {
        if intent.position != root.through + 1 + index as u64 {
            return Err(format!("tail position {} is not contiguous", intent.position).into());
        }
    }
    if root.through + tail.len() as u64 != model::POSITIONS {
        return Err("the supplied continuation does not complete eight positions".into());
    }
    let ids: BTreeSet<u64> = tail.iter().map(|intent| intent.id).collect();
    if ids.len() != tail.len() || root.ops.iter().any(|old| ids.contains(&old.id)) {
        return Err("duplicate intent identity in the continuation".into());
    }
    Ok(tail)
}

fn publish_tail(
    dir: &Path,
    case: &Case,
    root: &mut Root,
    accepted: &mut Vec<AcceptedFrame>,
    tail: &[Intent],
    ledger: &mut Ledger,
) -> Result<()> {
    let schedule = store::schedule(case.layout, case.external);
    let mut generation = format::max_gen(dir, case.layout, ledger)?;
    let mut prev = accepted
        .last()
        .map(|item| item.frame.digest.clone())
        .unwrap_or(case.base_sha256.clone());
    for wave in schedule {
        let members: Vec<Intent> = wave
            .iter()
            .filter(|position| **position > root.through)
            .map(|position| -> Result<Intent> {
                let intent = tail
                    .iter()
                    .find(|intent| intent.position == *position)
                    .cloned()
                    .ok_or_else(|| format!("missing continuation intent {position}"))?;
                Ok(intent)
            })
            .collect::<Result<Vec<_>>>()?;
        if members.is_empty() {
            continue;
        }
        let mut next = root.clone();
        let entries = next.commit(&members);
        generation += 1;
        let frame = format::Frame::seal(
            case.layout,
            generation,
            &prev,
            members.clone(),
            entries,
            &next,
        );
        format::write_frame(dir, case.layout, &frame, Some(&next), VOTERS, ledger)?;
        format::install(dir, case.layout, &frame, Some(&next), ledger)?;
        prev = frame.digest.clone();
        accepted.push(AcceptedFrame {
            frame,
            votes: VOTERS,
            root: next.clone(),
        });
        *root = next;
    }
    Ok(())
}

fn provisional(dir: &Path, accepted: &[AcceptedFrame], ledger: &mut Ledger) -> Result<Value> {
    let candidates = store::files(&dir.join("prepared"))?;
    let candidate_path = candidates.iter().find(|path| {
        path.file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("candidate-"))
    });
    let successor_path = candidates.iter().find(|path| {
        path.file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("successor-"))
    });
    let Some(candidate_path) = candidate_path else {
        return Ok(json!({"prepared": false, "provisional": false}));
    };
    let candidate_bytes = store::read_counted(candidate_path, ledger)?;
    let candidate: Candidate = serde_json::from_slice(&candidate_bytes)?;
    if candidate
        .planned
        .iter()
        .chain(candidate.positions.iter())
        .any(|position| *position > model::POSITIONS)
    {
        return Err("a prepared candidate plans a position beyond the eight-position cap".into());
    }
    let mut out = json!({
        "prepared": true,
        "provisional": true,
        "choice": candidate.choice,
        "planned_positions": candidate.planned.len(),
        "executed_positions": candidate.members.len(),
        "candidate_sha256": sha256_hex(&candidate_bytes),
        "candidate_bytes": candidate_bytes.len(),
        "reused": false,
        "matched": false,
        "premature_refused": false,
        "successor": Value::Null,
    });
    if let Err(error) = guard::publishable_candidate(
        &candidate.choice,
        candidate.members.len(),
        candidate.planned.len(),
    ) {
        out["premature_refused"] = json!(true);
        out["refusal"] = json!(error.to_string());
        return Ok(out);
    }
    match accepted
        .iter()
        .find(|item| item.frame.members == candidate.members)
    {
        Some(item) => {
            let matched = item.frame.entries == candidate.entries
                && item.frame.state == candidate.state
                && item.frame.feed == candidate.feed
                && item.frame.prev == candidate.parent;
            out["matched"] = json!(matched);
        }
        None => out["stale_parent"] = json!(true),
    }
    if let Some(successor_path) = successor_path {
        let successor_bytes = store::read_counted(successor_path, ledger)?;
        let successor: Successor = serde_json::from_slice(&successor_bytes)?;
        if successor
            .positions
            .iter()
            .any(|position| *position > model::POSITIONS)
        {
            return Err(
                "a prepared successor plans a position beyond the eight-position cap".into(),
            );
        }
        let predecessor = accepted
            .iter()
            .find(|item| item.frame.state == successor.parent_state);
        match predecessor {
            Some(predecessor) => match accepted
                .iter()
                .find(|item| item.frame.members == successor.members)
            {
                Some(published) => {
                    let revalidated =
                        guard::revalidate(&successor, &predecessor.frame, &published.frame);
                    out["successor"] = json!({
                        "bytes": successor_bytes.len(),
                        "positions": successor.positions.len(),
                        "revalidated": revalidated,
                        "discarded": true,
                    });
                }
                None => {
                    out["successor"] = json!({
                        "bytes": successor_bytes.len(),
                        "positions": successor.positions.len(),
                        "revalidated": false,
                        "discarded": true,
                        "invalidated": true,
                    });
                }
            },
            None => {
                out["successor"] = json!({
                    "bytes": successor_bytes.len(),
                    "positions": successor.positions.len(),
                    "revalidated": false,
                    "discarded": true,
                    "invalidated": true,
                });
            }
        }
    }
    Ok(out)
}

/// Reconcile surviving authority before admitting further submissions.
pub fn recover(dir: &Path, pin: &str, missing: usize) -> Result<()> {
    let case = store::load_case(dir)?;
    if store::case_digest(dir)? != pin {
        return Err("case binding changed".into());
    }
    if missing >= VOTERS {
        return Err("missing voter index is out of range".into());
    }
    guard::refuse_premature(dir)?;
    let base_bytes = store::read(&dir.join("base/root.json"))?;
    if sha256_hex(&base_bytes) != case.base_sha256 {
        return Err("rooted base changed".into());
    }
    let base: model::BaseFile = serde_json::from_slice(&base_bytes)?;
    if base.root.through != 0 || !base.root.feed.is_empty() {
        return Err("the rooted base is not a stable empty prefix".into());
    }

    store::ensure_dir(&dir.join("coordinator"))?;
    store::lock(
        &dir.join("coordinator/writer.lock"),
        &format!("recovery-{missing}"),
    )?;

    let mut ledger = Ledger::default();
    let (frames, rejects) = format::history(
        dir,
        case.layout,
        Some(missing),
        &case.base_sha256,
        &mut ledger,
    )?;
    let mut roots = Vec::new();
    let mut root = base.root;
    for (frame, _) in &frames {
        let mut next = root.clone();
        let entries = next.commit(&frame.members);
        if entries != frame.entries
            || next.state_sha256() != frame.state
            || next.feed_sha256() != frame.feed
            || next.through != frame.coverage
        {
            return Err(
                format!("accepted frame {} disagrees with replay", frame.generation).into(),
            );
        }
        ledger.replay_positions += frame.members.len() as u64;
        ledger.replay_bytes += frame.bytes().len() as u64;
        roots.push(next.clone());
        root = next;
    }
    if ledger.replay_positions > model::REPLAY_CAP {
        return Err("replay exceeds the eight-position cap".into());
    }
    let before_through = root.through;
    let before_frames = frames.len();
    let before_votes: Vec<usize> = frames.iter().map(|(_, votes)| *votes).collect();
    let before = json!({
        "through": before_through,
        "frames": before_frames,
        "votes": before_votes,
        "rejects": rejects,
    });
    let mut accepted: Vec<AcceptedFrame> = frames
        .iter()
        .enumerate()
        .map(|(index, (frame, votes))| AcceptedFrame {
            frame: frame.clone(),
            votes: *votes,
            root: roots[index].clone(),
        })
        .collect();
    let adoption = crate::adopt::close(dir, &case, missing, &mut root, &mut accepted, &mut ledger)?;
    let input_needed = root.through < model::POSITIONS;
    let install =
        format::reconcile_install(dir, case.layout, &accepted, &case.base_sha256, &mut ledger)?;

    let repaired_before = format::repair_voters(dir, case.layout, &accepted, &mut ledger)?;
    let tail = tail_intents(dir, &case, &root, &mut ledger)?;
    publish_tail(dir, &case, &mut root, &mut accepted, &tail, &mut ledger)?;
    let install_after =
        format::reconcile_install(dir, case.layout, &accepted, &case.base_sha256, &mut ledger)?;
    let repaired =
        format::repair_voters(dir, case.layout, &accepted, &mut ledger)? + repaired_before;

    if root.through != model::POSITIONS {
        return Err("recovered history is not complete".into());
    }
    let request = root
        .ops
        .iter()
        .find(|v| v.id == model::REPLY_INTENT)
        .ok_or("continuation not committed")?;
    let reply = root.retry(request)?;
    let denied = root
        .ops
        .iter()
        .find(|v| v.id == 12)
        .ok_or("missing insert")?;
    if root.retry(denied) != Err("current policy forbids historical reply")
        || root.read("idx:a").is_some()
    {
        return Err("withdrawal resurrected an old reply".into());
    }
    let applications = root
        .feed
        .iter()
        .filter(|entry| entry.id == model::REPLY_INTENT)
        .count();
    if applications != 1 {
        return Err("the continuation intent was applied more than once".into());
    }
    let observed = root
        .answer(model::OBSERVED_INTENT)
        .ok_or("the observed read is not committed")?;
    let (confirmed, _) = format::history(dir, case.layout, None, &case.base_sha256, &mut ledger)?;
    let proof = confirmed.last().is_some_and(|(f, n)| {
        *n >= store::REQUIRED && f.feed == root.feed_sha256() && f.state == root.state_sha256()
    });
    let scan = crate::oracle::scan(dir, case.layout, &mut ledger)?;
    let installed = scan.state_view_match
        && scan.feed_sha256 == root.feed_sha256()
        && scan.state_sha256 == root.state_sha256();
    guard::exposure_guard(proof, installed, true)?;
    let reply_bytes = serde_json::to_vec(&reply)?;
    let io = store::put(&dir.join("coordinator/reply.json"), &reply_bytes)?;
    ledger.add(Cat::Manifest, io);
    let receipt = json!({
        "schema": "qoredb-prefix/receipt/v1",
        "through": root.through,
        "feed_sha256": root.feed_sha256(),
        "installed_sha256": accepted.last().map(|item| item.frame.digest.clone()),
        "positions": root.feed.len(),
    });
    let io = store::put(
        &dir.join("coordinator/receipt.json"),
        &serde_json::to_vec(&receipt)?,
    )?;
    ledger.add(Cat::Manifest, io);

    let accepted_votes = accepted.iter().map(|item| item.votes).min().unwrap_or(0);
    let provisional = provisional(dir, &accepted, &mut ledger)?;
    let report = json!({
        "schema": "qoredb-prefix/recovery/v1",
        "coordinator": format!("recovery-{missing}"),
        "missing_voter": missing,
        "base_sha256": case.base_sha256,
        "before": before,
        "adoption":adoption,
        "policy_denied":true,
        "install": {
            "records": install.installed,
            "repaired": install.repaired + install_after.repaired,
            "reinstall_bytes": install.reinstall_bytes + install_after.reinstall_bytes,
            "through": install_after.through,
            "chain_sha256": sha256_hex(canonical_json(&install_after.chain)?.as_bytes()),
        },
        "accepted_votes": accepted_votes,
        "published": {
            "frames": accepted.len() - before_frames,
            "positions": root.through - before_through,
            "votes": ledger.votes,
        },
        "repair": {"votes": repaired, "bytes": ledger.repair_bytes},
        "replay": {
            "positions": ledger.replay_positions,
            "cap": model::REPLAY_CAP,
            "feed_sha256": root.feed_sha256(),
            "state_sha256": root.state_sha256(),
        },
        "applications": applications,
        "reply": {"detail": reply.detail, "digest": reply.digest, "sha256": sha256_hex(&reply_bytes)},
        "observed": {"position": observed.position, "detail": observed.detail, "digest": observed.digest()},
        "receipt": receipt,
        "provisional": provisional,
        "scan": scan,
        "sources": {
            "case": true,
            "base": true,
            "voter_records": true,
            "voter_records_read": VOTERS - 1,
            "detached_paths_read": 0,
            "expected_paths_read": 0,
            "installed_records": true,
            "submission": input_needed && !case.external,
            "client_input": input_needed && case.external,
            "generator": 0,
            "client_file_contents": 0,
            "client_ack_existence_only": input_needed && case.external,
            "expected_present": false,
        },
        "ledger": ledger,
    });
    store::put(&dir.join("recovery.json"), &serde_json::to_vec(&report)?)?;
    println!(
        "{}",
        json!({"event": "recovered", "through": root.through, "missing": missing})
    );
    Ok(())
}
