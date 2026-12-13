//! One physical case: publisher kill, owner loss, recovery kill, final takeover.

use crate::evidence::C;
use crate::model::{self, Cut, Layout, Shape};
use crate::oracle;
use crate::store::{self, Ledger, Result};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, Stdio};
#[path = "process.rs"]
mod process;
use process::{boundary, drain, group_command, kill_group, wait_gone};

pub struct CaseOutcome {
    pub row: Value,
    pub survivor: String,
}

fn frame_bytes(dir: &Path, frame: &str) -> Result<u64> {
    let path = dir.join(frame).join("packets");
    let mut bytes = 0;
    if path.exists() {
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            if entry.path().extension().is_some_and(|ext| ext == "bin") {
                bytes += entry.metadata()?.len();
            }
        }
    }
    Ok(bytes)
}

fn forbidden_key(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.keys().any(|key| key == "cut" || key == "shape") || map.values().any(forbidden_key)
        }
        Value::Array(items) => items.iter().any(forbidden_key),
        _ => false,
    }
}

fn packet_state(dir: &Path, frame: &str) -> Result<(usize, usize, Vec<usize>)> {
    let path = dir.join(frame).join("packets");
    let mut names = Vec::new();
    if path.exists() {
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            if entry.path().extension().is_some_and(|ext| ext == "bin") {
                names.push(entry.path());
            }
        }
    }
    names.sort();
    let mut complete = 0;
    let mut sizes = Vec::new();
    for name in &names {
        let len = fs::metadata(name)?.len() as usize;
        sizes.push(len);
        if len == model::WIDTH {
            complete += 1;
        }
    }
    Ok((names.len(), complete, sizes))
}

fn phase(live: &Path, cut: Cut) -> Result<Value> {
    let a = live.join(if live.join("vA").is_dir() {
        "vA"
    } else {
        "ownerA"
    });
    let b = live.join(if live.join("vB").is_dir() {
        "vB"
    } else {
        "ownerB"
    });
    let prior_accepts =
        a.join("prior/accept.json").exists() && b.join("prior/accept.json").exists();
    if !prior_accepts {
        return Err("the previous acknowledged frame is not complete".into());
    }
    let target_a = a.join("target/frame.json").exists();
    let target_b = b.join("target/frame.json").exists();
    let accept_a = a.join("target/accept.json").exists();
    let accept_b = b.join("target/accept.json").exists();
    let proposal = live.join("issuer/target_proposal.json").exists();
    let reply = live.join("issuer/target_reply.json").exists();
    let observed = match cut {
        Cut::Assembly => {
            let (files, _, sizes) = packet_state(&a, "target")?;
            if target_a
                || target_b
                || accept_b
                || packet_state(&b, "target")?.2 != sizes
                || accept_a
                || proposal
                || reply
                || files != 4
                || sizes != vec![12500, 12500, 12500, 5000]
            {
                return Err("assembly cut did not leave four deterministic partial packets".into());
            }
            "assembly_partial"
        }
        Cut::Ready => {
            if !target_a || !target_b || accept_a || accept_b || !proposal || reply {
                return Err("ready cut is not readiness before votes".into());
            }
            "ready_before_vote"
        }
        Cut::One => {
            if !target_a || !target_b || !accept_a || accept_b || !proposal || reply {
                return Err("one cut did not leave exactly one acceptance".into());
            }
            "one_acceptance"
        }
        Cut::Both => {
            if !target_a || !target_b || !accept_a || !accept_b || !proposal || reply {
                return Err("both cut did not leave two acceptances and no reply".into());
            }
            "both_acceptances"
        }
        Cut::Reply => {
            if !target_a || !target_b || !accept_a || !accept_b || !proposal || !reply {
                return Err("reply cut did not leave a reachable reply".into());
            }
            "reply_pending"
        }
    };
    Ok(json!({
        "observed":observed,
        "target_a_frame":target_a,"target_b_frame":target_b,
        "accept_a":accept_a,"accept_b":accept_b,
        "proposal":proposal,"reachable_reply":reply,
        "prior_accepts":prior_accepts
    }))
}

fn rename(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(from, to)?;
    Ok(())
}

pub fn run_case(
    out: &Path,
    index: usize,
    layout: Layout,
    cut: Cut,
    shape: Shape,
    plan_sha256: &str,
    protocol_sha256: &str,
) -> Result<CaseOutcome> {
    let name = format!("case-{index:03}");
    let live = out.join("live");
    store::fresh(&live)?;
    store::ensure_dir(&live.join("vA"))?;
    store::ensure_dir(&live.join("vB"))?;
    let case = model::case_file(layout, plan_sha256, protocol_sha256);
    let case_bytes = serde_json::to_vec(&case)?;
    store::put(&live.join("case.json"), &case_bytes)?;

    let mut publisher = group_command(&[
        "publish",
        live.to_str().ok_or("non-utf8 path")?,
        layout.name(),
        cut.name(),
        shape.name(),
    ])?;
    let mut publisher_stderr = publisher.stderr.take().ok_or("publisher stderr")?;
    let owner_pids = boundary(&mut publisher, &mut publisher_stderr)?;
    kill_group(publisher.id())?;
    let status = publisher.wait()?;
    if status.signal() != Some(9) {
        return Err(format!("publisher cut by {:?}, not SIGKILL", status.signal()).into());
    }
    let publisher_error = drain(&mut publisher_stderr)?;
    if !publisher_error.trim().is_empty() {
        return Err(format!("publisher wrote to stderr: {publisher_error}").into());
    }
    wait_gone(&owner_pids)?;
    let observed_phase = phase(&live, cut)?;

    let retired = out.join("retired").join(&name);
    store::ensure_dir(&retired)?;
    rename(&live.join("vB"), &retired.join("ownerB"))?;
    let survivor_manifest = store::manifest(&live, &[])?;
    let survivor = store::manifest_sha256(&survivor_manifest);

    let mut recovery1 = group_command(&["recover", live.to_str().ok_or("non-utf8 path")?, "1"])?;
    let mut recovery1_stderr = recovery1.stderr.take().ok_or("recovery stderr")?;
    let mut recovery1_stdout = BufReader::new(recovery1.stdout.take().ok_or("recovery stdout")?);
    let mut event = String::new();
    recovery1_stdout.read_line(&mut event)?;
    if event.trim().is_empty() {
        return Err(format!("first takeover failed: {}", drain(&mut recovery1_stderr)?).into());
    }
    let recovery_event: Value = serde_json::from_str(&event)?;
    kill_group(recovery1.id())?;
    let recovery1_status = recovery1.wait()?;
    if recovery1_status.signal() != Some(9) {
        return Err("recovery 1 was not interrupted by SIGKILL".into());
    }
    let recovery1_error = drain(&mut recovery1_stderr)?;
    if !recovery1_error.trim().is_empty() {
        return Err(format!("recovery 1 wrote to stderr: {recovery1_error}").into());
    }
    let recovery1_bytes = store::read(&live.join("recovery1.json"))?;
    rename(
        &live.join("recovery1.json"),
        &retired.join("recovery1.json"),
    )?;
    rename(&live.join("vA"), &retired.join("ownerA"))?;
    rename(&live.join("issuer"), &retired.join("issuer"))?;
    rename(&live.join("case.json"), &retired.join("case.json"))?;
    let remaining: Vec<String> = fs::read_dir(&live)?
        .map(|entry| entry.map(|e| e.file_name().to_string_lossy().to_string()))
        .collect::<std::result::Result<_, _>>()?;
    if remaining != vec![C.to_string()] {
        return Err(format!("live evidence is not C alone: {remaining:?}").into());
    }
    store::ensure_dir(&live.join("vD"))?;

    let recovery2 = Command::new(std::env::current_exe()?)
        .arg("recover")
        .arg(&live)
        .arg("2")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()?;
    if !recovery2.status.success() {
        return Err(format!(
            "recovery 2 failed: {}",
            String::from_utf8_lossy(&recovery2.stderr).trim()
        )
        .into());
    }
    store::put(&live.join("recovery1.json"), &recovery1_bytes)?;
    let destination = out.join("cases").join(&name);
    rename(&live, &destination)?;
    let (outcome, transcript) = reconstruct(out, index, layout, cut, shape)?;
    if outcome.survivor != survivor
        || transcript["phase"] != observed_phase
        || outcome.row["recovery1"]["event"] != recovery_event["event"]
    {
        return Err("retired files differ from the observed failure boundary".into());
    }
    store::put(
        &destination.join("transcript.json"),
        &serde_json::to_vec(&transcript)?,
    )?;
    Ok(outcome)
}

pub fn reconstruct(
    out: &Path,
    index: usize,
    layout: Layout,
    cut: Cut,
    shape: Shape,
) -> Result<(CaseOutcome, Value)> {
    let name = format!("case-{index:03}");
    let live = out.join("cases").join(&name);
    let retired = out.join("retired").join(&name);
    let observed_phase = phase(&retired, cut)?;
    let case_bytes = store::read(&retired.join("case.json"))?;
    let case: model::CaseFile = store::parse(&case_bytes)?;
    model::validate_case(&case)?;
    let case_sha256 = sha256_hex(&case_bytes);
    let mut survivor_manifest =
        std::collections::BTreeMap::from([("case.json".to_owned(), case_sha256.clone())]);
    for (path, site) in [("ownerA", "vA"), ("issuer", "issuer")] {
        for (file, hash) in store::manifest(&retired.join(path), &[])? {
            survivor_manifest.insert(format!("{site}/{file}"), hash);
        }
    }
    let survivor = store::manifest_sha256(&survivor_manifest);
    let recovery1_bytes = store::read(&retired.join("recovery1.json"))?;
    let recovery1_report: Value = store::parse(&recovery1_bytes)?;
    let recovery1_sha256 = sha256_hex(&recovery1_bytes);
    let recovery2_bytes = store::read(&live.join("recovery2.json"))?;
    let recovery2_report: Value = store::parse(&recovery2_bytes)?;
    let recovery2_sha256 = sha256_hex(&recovery2_bytes);
    let expected = match cut {
        Cut::Assembly => model::Answer::unknown("assembly_incomplete"),
        Cut::Ready => model::Answer::unknown("ready_before_vote"),
        Cut::One | Cut::Both | Cut::Reply => model::Answer::of(&model::fixture(shape)),
    };
    let mut scan_ledger = Ledger::default();
    let scan = oracle::scan(&live, shape, &expected, &mut scan_ledger)?;

    let mut work = Ledger::default();
    for owner in ["ownerA", "ownerB", "issuer"] {
        let (ledger, _, _) = store::journal_totals(&retired.join(owner).join("journal.jsonl"))?;
        work.merge(&ledger);
    }
    let mut first_ledger: Ledger = serde_json::from_value(recovery1_report["ledger"].clone())?;
    first_ledger.writes += 1;
    first_ledger.bytes += recovery1_bytes.len() as u64;
    first_ledger.syncs += 1;
    work.merge(&first_ledger);
    let mut second_ledger: Ledger = serde_json::from_value(recovery2_report["ledger"].clone())?;
    second_ledger.writes += 1;
    second_ledger.bytes += recovery2_bytes.len() as u64;
    second_ledger.syncs += 1;
    work.merge(&second_ledger);

    let protected: Value =
        serde_json::from_slice(&store::read(&live.join(C).join("protected.json"))?)?;
    let private_cut = json!({
        "label":"private",
        "public":false,
        "authority":"none",
        "complete":protected["target"]["complete"],
        "accepted":protected["target"]["accepted"],
        "packets":protected["target"]["packets"],
        "partial_packets":protected["target"]["partial_packets"],
        "reply_uncertain":protected["target"]["reply_uncertain"],
        "possibly_chosen":protected["possibly_chosen"],
    });
    let replay_first = if protected["target"]["accepted"] == json!(true)
        || protected["target"]["complete"] == json!(true)
    {
        2
    } else {
        1
    };
    let replay_second = recovery2_report["replay_positions"].as_u64().unwrap_or(2);
    let replay = replay_first.max(replay_second);
    let checks = json!({
        "independent_scan": scan.matches_recovery && scan.matches_generator,
        "scan_matches_generator": scan.matches_generator,
        "missing_not_miss": !(protected["verdict"] == "Unknown" && matches!(&scan.answer, model::Answer::Miss { .. })),
        "seam_only": scan.seam_only,
        "empty_complete": scan.empty_complete,
        "previous_ack_preserved": scan.previous_ack_preserved,
        "replay_bounded": replay <= model::REPLAY_CAP,
        "single_survivor_not_authorization": recovery1_report["verdict"] != "PossiblyChosen" || protected["authorized"] == json!(false),
        "reprotected_before_release": recovery1_report["verdict"] != "PossiblyChosen" || protected["possibly_chosen"] == json!(true),
        "no_invented_publication": recovery1_report["verdict"] != "Unknown" || recovery2_report["verdict"] == "Unknown",
        "b_not_rejection": recovery1_report["b_treated_as_rejection"] == json!(false),
        "stop_labels_hidden": !forbidden_key(&serde_json::from_slice::<Value>(&case_bytes)?),
        "generator_free": recovery2_report["sources"]["generator"] == json!(0),
        "originals_inaccessible": recovery2_report["sources"]["owner_a"] == json!(false) && recovery2_report["sources"]["issuer"] == json!(false),
    });
    let outcomes = json!({
        "retry":{
            "kind": recovery2_report["answer"]["kind"],
            "stable": recovery2_report["retry_stable"],
            "exactly_once": recovery2_report["exactly_once"],
            "answer_sha256": recovery2_report["answer_sha256"],
            "reply_sha256": recovery2_report["reply_sha256"],
            "request_sha256": case.target.activation.sha256(),
        },
        "feed":{
            "entries": recovery2_report["feed"].as_array().map(Vec::len).unwrap_or(0),
            "ordered": recovery2_report["feed_ordered"],
            "sha256": recovery2_report["feed_sha256"],
            "previous_preserved": recovery2_report["previous_ack_preserved"],
        },
        "private_cut": private_cut,
    });
    let cleanup: Option<Value> = match store::read_opt(&live.join(C).join("target/cleanup.json"))? {
        Some(bytes) => Some(serde_json::from_slice(&bytes)?),
        None => None,
    };
    let resident = if layout == Layout::Resident {
        let issuer_bytes = frame_bytes(&retired.join("issuer"), "target")?;
        let owner_bytes = frame_bytes(&retired.join("ownerA"), "target")?
            + frame_bytes(&retired.join("ownerB"), "target")?;
        json!({
            "prior_frame_replicated_bytes":owner_bytes,
            "issuer_target_bytes":issuer_bytes,
            "full_local_work_beforehand_bytes":issuer_bytes + owner_bytes,
            "staging_time_measured":false,
            "pins_released":cleanup.as_ref().map(|value| value["pins_released"].clone()).unwrap_or(json!(0)),
            "cleanup_present":cleanup.is_some(),
            "published":recovery2_report["verdict"] == "Decided",
        })
    } else {
        Value::Null
    };
    let row = json!({
        "layout":layout.name(),
        "cut":cut.name(),
        "shape":shape.name(),
        "case":name,
        "case_sha256":case_sha256,
        "phase":observed_phase["observed"],
        "publisher":{"signal":9,"owners_gone":true},
        "removals":{"owner_b":true,"owner_a":true,"issuer":true,"case_metadata":true},
        "survivor":{"sha256":survivor,"files":survivor_manifest.len()},
        "recovery1":{
            "signal":9,"event":if protected["possibly_chosen"]==true{"protected"}else{"unknown"},
            "verdict":recovery1_report["verdict"],"reason":recovery1_report["reason"],
            "protected_sha256":recovery1_report["protected_sha256"],
            "single_acceptance":recovery1_report["single_acceptance"],
            "b_treated_as_rejection":recovery1_report["b_treated_as_rejection"],
        },
        "recovery2":{
            "verdict":recovery2_report["verdict"],"reason":recovery2_report["reason"],
            "answer":recovery2_report["answer"],"answer_sha256":recovery2_report["answer_sha256"],
            "feed_sha256":recovery2_report["feed_sha256"],
            "reply_sha256":recovery2_report["reply_sha256"],
            "replacement_used":recovery2_report["replacement_used"],
            "prior_replicated":recovery2_report["prior_replicated"],
            "changed_retry_denied":recovery2_report["changed_retry_denied"],
            "fresh_quorum":recovery2_report["fresh_quorum"],
            "replay_positions":recovery2_report["replay_positions"],
        },
        "outcomes":outcomes,
        "scan":{
            "verdict":scan.verdict,"answer":scan.answer,"answer_sha256":scan.answer_sha256,
            "feed_entries":scan.feed_entries,"feed_sha256":scan.feed_sha256,
            "prior_root_sha256":scan.prior_root_sha256,
            "target_root_sha256":scan.target_root_sha256,
            "packet_counts":scan.packet_counts,
        },
        "checks":checks,
        "resident":resident,
        "work":work,
        "audit_scan":scan_ledger,
        "limits":[
            "one local filesystem; a local fsync is not independent media or remote durability",
            "digests bind bytes and intents; they are not signatures, attestations or deployment authorization",
            "counted bytes and syncs are file payload and call counts, not device latency, energy or billing",
            "file contents are fsynced; directory entries are not separately fsynced",
            "owner loss is a directory removal on one host, not a partition or a second machine failure",
            "removed owners and issuer records are renamed under retired/ for audit; recovery is not given that path",
            "the resident pin frame is generated and charged inside this trial, not issued earlier by an external owner",
            "recovery is not sandboxed; it is not given the retired paths, generator or expected answer, and its code reads none of them",
        ],
    });
    let files = store::manifest(&live, &["transcript.json"])?;
    let retired_files = store::manifest(&retired, &[])?;
    let transcript = json!({
        "schema":"qoredb-ingress/case/v1",
        "case":name,"layout":layout.name(),"cut":cut.name(),"shape":shape.name(),
        "case_sha256":case_sha256,
        "phase":observed_phase,
        "survivor":{"sha256":survivor,"manifest":survivor_manifest},
        "recovery1":{"sha256":recovery1_sha256,"report":recovery1_report},
        "recovery2":{"sha256":recovery2_sha256,"report":recovery2_report},
        "scan":scan.answer,
        "checks":checks,
        "files":files,
        "retired":retired_files,
        "work":work,
    });
    Ok((CaseOutcome { row, survivor }, transcript))
}

pub fn matrix() -> Vec<(Layout, Cut, Shape)> {
    let mut out = Vec::with_capacity(30);
    for layout in Layout::ALL {
        for cut in Cut::ALL {
            for shape in Shape::ALL {
                out.push((layout, cut, shape));
            }
        }
    }
    out
}
