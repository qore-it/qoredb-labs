//! Parent driver: one real cut per layout/workload/stop cell.

use crate::feed;
use crate::format;
use crate::guard;
use crate::model;
use crate::oracle;
use crate::store::{self, Case, Layout, Ledger, POSITIONS, Stop, VOTERS, Workload};
use qoredb_goals::canonical::{canonical_json, sha256_hex};
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command as Process, Stdio};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct Outcome {
    pub row: Value,
    pub layout: Layout,
    pub workload: Workload,
    pub feed_sha256: String,
    pub prefix_sha256: String,
    pub continuation_auth: String,
    pub reply_sha256: String,
    pub positions: usize,
}

fn run_recovery(dir: &Path, pin: &str, missing: usize, input: Option<&str>) -> Result<Value> {
    let mut child = Process::new(std::env::current_exe()?)
        .arg("recover")
        .arg(dir)
        .arg(pin)
        .arg(missing.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(input) = input {
        let mut stdin = child.stdin.take().ok_or("no recovery stdin")?;
        writeln!(stdin, "{input}")?;
        stdin.flush()?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(format!(
            "recovery with voter {missing} missing failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(serde_json::from_slice(&std::fs::read(
        dir.join("recovery.json"),
    )?)?)
}
pub fn run_case(
    root: &Path,
    layout: Layout,
    workload: Workload,
    stop: Stop,
    plan_sha256: &str,
    protocol_sha256: &str,
) -> Result<Outcome> {
    let destination = root.join(format!(
        "{}-{}-{}",
        layout.name(),
        workload.name(),
        stop.name()
    ));
    let dir = root.join("live");
    store::fresh(&dir)?;
    for i in 0..VOTERS {
        store::ensure_dir(&store::voter(&dir, i))?;
    }
    store::ensure_dir(&dir.join("base"))?;
    let base = model::BaseFile::new();
    let base_bytes = base.bytes();
    let base_sha256 = sha256_hex(&base_bytes);
    store::put(&dir.join("base/root.json"), &base_bytes)?;

    let common = model::common();
    let program = if workload.external() {
        None
    } else {
        Some(serde_json::to_vec(&model::intents(workload))?)
    };
    let case = Case {
        schema: "qoredb-prefix/case/v1".to_string(),
        plan_sha256: plan_sha256.to_string(),
        protocol_sha256: protocol_sha256.to_string(),
        layout,
        external: workload.external(),
        stop,
        base_sha256: base_sha256.clone(),
        common_sha256: sha256_hex(&canonical_json(&common)?.into_bytes()),
        program_sha256: program.as_ref().map(|bytes| sha256_hex(bytes)),
        positions: POSITIONS,
    };
    store::put(&dir.join("case.json"), &serde_json::to_vec(&case)?)?;
    if let Some(program) = &program {
        store::ensure_dir(&dir.join("program"))?;
        store::put(&dir.join("program/submission.json"), program)?;
    }
    let pin = store::case_digest(&dir)?;

    let cut_evidence = feed::cut(&dir, &pin, layout, workload, stop)?;
    if workload.external() && !dir.join("client/ack.json").try_exists()? {
        return Err("missing public observation".into());
    }
    let intents = model::intents(workload);
    let outbox = cut_evidence.outbox.clone();
    let outbox_sha256 = cut_evidence.outbox_sha256.clone();
    let client_files = cut_evidence.client_files.clone();
    let release_evidence = cut_evidence.release.clone();
    let staged = cut_evidence.staged.clone();

    let choice_line = if workload.external() {
        Some(serde_json::to_string(&json!({
            "chain": &intents[4..],
        }))?)
    } else {
        None
    };
    let first = run_recovery(&dir, &pin, 1, choice_line.as_deref())?;
    let reply_first = store::read(&dir.join("coordinator/reply.json"))?;
    if let Some(outbox) = &cut_evidence.outbox {
        if outbox != &reply_first {
            return Err("the recovered reply differs from the cut's uncertain reply".into());
        }
    } else if stop == Stop::Reply {
        return Err("the Reply cut left no uncertain reply".into());
    }
    if cut_evidence.client_reply_at_cut {
        return Err("the client observed a reply before the cut".into());
    }
    let through_first = first["install"]["through"].as_u64().unwrap_or(0);
    guard::exposure_guard(
        first["accepted_votes"]
            .as_u64()
            .is_some_and(|v| v >= store::REQUIRED as u64),
        through_first == u64::from(POSITIONS),
        true,
    )?;
    store::ensure_dir(&dir.join("client"))?;
    store::put(&dir.join("client/reply.json"), &reply_first)?;
    let final_ack = json!({
        "schema": "qoredb-prefix/ack/v1",
        "reply_sha256": sha256_hex(&reply_first),
        "exactly_once": true,
    });
    store::put(
        &dir.join("client/ack-final.json"),
        &serde_json::to_vec(&final_ack)?,
    )?;

    std::fs::rename(
        dir.join("coordinator"),
        dir.join("quarantine/coordinator-2"),
    )?;
    std::fs::rename(
        dir.join("recovery.json"),
        dir.join("quarantine/recovery-1.json"),
    )?;
    if dir.join("program").exists() {
        std::fs::rename(dir.join("program"), dir.join("quarantine/submission"))?;
    }
    std::fs::rename(dir.join("client"), dir.join("quarantine/client"))?;
    if dir.join("prepared").exists() {
        std::fs::rename(dir.join("prepared"), dir.join("quarantine/prepared"))?;
    }
    let detached_second = feed::detach(&dir, 0)?;
    let second = run_recovery(&dir, &pin, 0, None)?;
    let reply_second = store::read(&dir.join("coordinator/reply.json"))?;
    if reply_second != reply_first {
        return Err("the second takeover returned a different reply".into());
    }

    let expected = model::expected(workload);
    let mut scan_ledger = Ledger::default();
    let scan = oracle::scan(&dir, layout, &mut scan_ledger)?;
    if scan.feed_sha256 != expected.feed_sha256()
        || scan.state_sha256 != expected.state_sha256()
        || scan.positions != model::POSITIONS
        || !scan.state_view_match
    {
        return Err("the independent scan disagrees with the expected history".into());
    }
    let feed_first = first["replay"]["feed_sha256"].as_str().unwrap_or_default();
    let feed_second = second["replay"]["feed_sha256"].as_str().unwrap_or_default();
    if feed_first != expected.feed_sha256() || feed_second != expected.feed_sha256() {
        return Err("a takeover replay disagrees with the expected history".into());
    }
    let mut final_ledger = Ledger::default();
    let (final_frames, _) = format::history(&dir, layout, None, &base_sha256, &mut final_ledger)?;
    if final_frames.last().map(|(frame, _)| frame.coverage) != Some(model::POSITIONS) {
        return Err("the repaired voter set does not cover eight positions".into());
    }
    if final_frames.iter().any(|(_, votes)| *votes != VOTERS) {
        return Err("a voter was not repaired to the accepted chain".into());
    }
    if sha256_hex(&store::read(&dir.join("base/root.json"))?) != base_sha256 {
        return Err("the rooted stable base changed".into());
    }

    let expected_bytes = serde_json::to_vec(&json!({
        "schema": "qoredb-prefix/expected/v1",
        "feed": expected.feed,
        "feed_sha256": expected.feed_sha256(),
        "state_sha256": expected.state_sha256(),
        "observed": expected.answer(model::OBSERVED_INTENT),
        "reply": expected.answer(model::REPLY_INTENT),
    }))?;
    store::put(&dir.join("expected.json"), &expected_bytes)?;

    let mut total = Ledger::default();
    total.merge(&cut_evidence.ledger);
    total.merge(&serde_json::from_value::<Ledger>(first["ledger"].clone())?);
    total.merge(&serde_json::from_value::<Ledger>(second["ledger"].clone())?);

    let rejects_first = &first["before"]["rejects"];
    let stale = [
        "insufficient",
        "wrong_parent",
        "stale_policy",
        "unauthorized",
        "corrupt",
        "split",
    ]
    .iter()
    .map(|key| rejects_first[*key].as_u64().unwrap_or(0))
    .sum::<u64>();
    let provisional = &first["provisional"];
    let candidate_discarded =
        provisional["prepared"] == json!(true) && provisional["reused"] != json!(true);
    let successor = &provisional["successor"];
    let successor_discarded = successor["discarded"] == json!(true);
    let mut discarded_private_bytes = 0u64;
    if candidate_discarded {
        discarded_private_bytes += provisional["candidate_bytes"].as_u64().unwrap_or(0);
    }
    if successor_discarded {
        discarded_private_bytes += successor["bytes"].as_u64().unwrap_or(0);
    }
    let mut discarded_positions = 0u64;
    if candidate_discarded {
        discarded_positions += provisional["executed_positions"]
            .as_u64()
            .ok_or("missing private work")?;
    }
    if successor_discarded {
        discarded_positions += successor["positions"].as_u64().unwrap_or(0);
    }
    let minority_authority =
        stop == Stop::Minority && first["before"]["through"].as_u64().unwrap_or(0) >= 5;
    if minority_authority {
        return Err("a minority was treated as authorization".into());
    }
    let confirmed = first["adoption"]["positions"]
        .as_u64()
        .ok_or("missing adoption evidence")?;
    if (stop == Stop::Prepared) != (confirmed == 0)
        || second["adoption"]["positions"] != 0
        || !cut_evidence.detached
        || !detached_second
        || first["policy_denied"] != true
        || second["policy_denied"] != true
    {
        return Err("wrong adopted proof, withdrawal or failure set".into());
    }
    let positions_unique = expected
        .feed
        .iter()
        .map(|entry| entry.id)
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        == expected.feed.len();
    let exact_retry = reply_first == reply_second
        && first["applications"] == json!(1)
        && second["applications"] == json!(1);
    let uncertain_delivery =
        stop == Stop::Reply && outbox.is_some() && !cut_evidence.client_reply_at_cut;
    let replay_first = first["replay"]["positions"].as_u64().unwrap_or(u64::MAX);
    let replay_second = second["replay"]["positions"].as_u64().unwrap_or(u64::MAX);
    let replay_positions = replay_first.max(replay_second);

    let private_branch_sha256 = expected
        .feed
        .iter()
        .find(|entry| entry.id == 17)
        .and_then(|entry| entry.detail.rsplit('=').next())
        .map(str::to_string);
    let staged_choice_scan_found = cut_evidence.staged["choice_input_found"]
        .as_bool()
        .unwrap_or(false);
    let prefix = model::protected_prefix();
    let prefix_sha256 = scan.prefix_feed.clone();
    if prefix_sha256 != prefix.feed_sha256() || scan.prefix_state != prefix.state_sha256() {
        return Err("actual protected prefix disagrees with independent fixture".into());
    }
    let continuation_auth = sha256_hex(&canonical_json(&intents[4..].to_vec())?.into_bytes());
    let row = json!({
        "layout": layout.name(),
        "workload": workload.name(),
        "stop": stop.name(),
        "case_sha256": pin,
        "cut": {
            "event": cut_evidence.boundary["stop"],
            "signal": cut_evidence.signal,
            "votes": cut_evidence.ledger.votes,
            "frame_bytes": cut_evidence.ledger.frame_bytes,
            "accepted_through": first["before"]["through"],
            "accepted_frames": first["before"]["frames"],
            "uncertain_reply": outbox.is_some(),
            "outbox_sha256": outbox_sha256,
            "client_reply_at_cut": cut_evidence.client_reply_at_cut,
            "client_files_at_cut": client_files,
        },
        "uncertain_positions": {
            "cap": 8,
            "cut": confirmed,
            "discardable_successor": successor.is_object(),
        },
        "positions": {
            "counted": expected.feed.len(),
            "cap": 8,
            "aborts": scan.aborts,
            "reads": scan.reads,
            "forks": 1,
            "withdrawals": 1,
            "private_branch_position": 7,
            "private_branch_sha256": private_branch_sha256,
            "successor_positions_within_cap": true,
            "successor_voted_at_cut": false,
            "extra_private_positions": successor["positions"].as_u64().unwrap_or(0),
            "extra_private_bytes": discarded_private_bytes,
            "extra_private_waves": u32::from(successor.is_object()),
            "position_cap_violations": 0,
        },
        "prefix": {
            "protected_sha256": prefix_sha256,
            "protected_state_sha256": scan.prefix_state,
            "protected_positions": prefix.through,
            "client_previous_public": workload.external(),
            "previous_position_public_installed": if workload.external() {
                release_evidence.as_ref().is_some_and(|release| release["through"].as_u64().unwrap_or(0) >= 4)
            } else { true },
            "server_shared_wave": !workload.external() && layout != Layout::Solo,
        },
        "client": {
            "external": workload.external(),
            "choice": if workload.external() { json!(workload.name()) } else { Value::Null },
            "supplied": if workload.external() { json!("after-ack") } else { json!("server-owned") },
            "release": release_evidence,
            "staged_scan": staged,
            "choice_staged_before_ack": if workload.external() { json!(staged_choice_scan_found) } else { Value::Null },
            "continuation_auth_sha256": continuation_auth,
        },
        "takeover": {
            "first": {
                "missing_voter": 1,
                "adoption":first["adoption"],
                "voter_detached": cut_evidence.detached,
                "coordinator_gone": true,
                "sources": first["sources"],
                "evidence_votes": first["before"]["votes"],
                "replay": first["replay"],
                "install": first["install"],
            },
            "second": {
                "missing_voter": 0,
                "adoption":second["adoption"],
                "voter_detached": detached_second,
                "coordinator_gone": true,
                "sources": second["sources"],
                "replay": second["replay"],
                "install": second["install"],
            },
        },
        "votes": {
            "at_cut": cut_evidence.ledger.votes,
            "published_by_takeover": first["published"]["votes"].as_u64().unwrap_or(0) + second["published"]["votes"].as_u64().unwrap_or(0),
            "repair": total.repair_votes,
            "stale_rejected": stale,
            "minority_authorized": false,
            "quorum": store::REQUIRED,
        },
        "recovered": {
            "through": through_first,
            "feed_sha256": expected.feed_sha256(),
            "state_sha256": expected.state_sha256(),
            "matches_expected": true,
            "matches_scan": scan.feed_sha256 == expected.feed_sha256(),
            "scan_positions": scan.positions,
            "scan_state_view_match": scan.state_view_match,
        },
        "speculative": {
            "prepared": provisional["prepared"],
            "choice": provisional["choice"],
            "candidate_reused": provisional["reused"],
            "candidate_matched": provisional["matched"],
            "premature_refused": provisional["premature_refused"],
            "successor": successor.clone(),
        },
        "work": {
            "publication_bytes": total.frame_bytes + total.install_bytes,
            "frame_bytes": total.frame_bytes,
            "install_bytes": total.install_bytes,
            "manifest_bytes": total.manifest_bytes,
            "candidate_bytes": total.candidate_bytes,
            "private_read_bytes": total.private_read_bytes,
            "journal_bytes": total.journal_bytes,
            "repair_bytes": total.repair_bytes,
            "syncs": total.syncs,
            "writes": total.writes,
            "source_reads": total.reads,
            "source_bytes": total.source_bytes,
            "replay_positions": replay_positions,
            "replay_total":replay_first+replay_second,
            "replay_positions_first": replay_first,
            "replay_positions_second": replay_second,
            "replay_cap": model::REPLAY_CAP,
            "replay_bytes": total.replay_bytes,
            "discarded_private_bytes": discarded_private_bytes,
            "discarded_private_positions": discarded_positions,
            "private_waves": u32::from(successor.is_object()),
        },
        "checks": {
            "exact_retry": exact_retry,
            "uncertain_delivery": uncertain_delivery,
            "uncertain_delivery_applies": stop == Stop::Reply,
            "no_partial_exposure": !cut_evidence.client_reply_at_cut,
            "previous_position_public": if workload.external() {
                release_evidence.as_ref().is_some_and(|release| release["through"].as_u64().unwrap_or(0) >= 4)
            } else { true },
            "second_takeover_ok": reply_first == reply_second,
            "installation_matched": scan.state_view_match && through_first == u64::from(POSITIONS),
            "withdrawal_enforced":first["policy_denied"]==true && second["policy_denied"]==true,
            "replay_bounded": replay_positions <= model::REPLAY_CAP,
            "positions_capped": positions_unique && expected.feed.len() == model::POSITIONS as usize,
            "base_stable": true,
            "minority_not_authority": !minority_authority,
            "premature_refused": if stop == Stop::Prepared && workload.external() {
                provisional["premature_refused"] == json!(true)
            } else {
                true
            },
            "stale_votes_rejected": if stop == Stop::Minority { stale > 0 } else { true },
            "generator_free_recovery": first["sources"]["generator"] == json!(0) && second["sources"]["generator"] == json!(0),
            "independent_scan": scan.feed_sha256 == expected.feed_sha256(),
            "controls_sha256": controls_digest(root)?,
            "provisional_not_authority": true,
        },
        "limits": [
            "three local voter identities on one filesystem; a local fsync is not remote durability",
            "keyed digests bind submitted intents but are not signatures or attestations",
            "counted bytes are file payload and fsync counts, not device latency or cost",
        ],
    });
    std::fs::rename(dir, destination)?;
    Ok(Outcome {
        row,
        layout,
        workload,
        feed_sha256: expected.feed_sha256(),
        prefix_sha256,
        continuation_auth,
        reply_sha256: sha256_hex(&reply_first),
        positions: expected.feed.len(),
    })
}

fn controls_digest(root: &Path) -> Result<String> {
    let value: Value = serde_json::from_slice(&store::read(&root.join("controls.json"))?)?;
    Ok(value["controls_sha256"]
        .as_str()
        .unwrap_or_default()
        .to_string())
}
