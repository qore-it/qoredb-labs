//! One physical case: publisher SIGKILL, owner loss, recovery SIGKILL, takeover.

use crate::model::{self, BASE_SEED, Cut, Layout, REPLAY_CAP, Shape};
use crate::oracle;
use crate::process;
use crate::record::{Intent, Protected};
use crate::recover::{C, D};
use crate::store::{self, Ledger, Result};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::splice::fixture;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, Stdio};

pub struct CaseOutcome {
    pub row: Value,
}

#[derive(Clone, Copy)]
pub struct Cell {
    pub index: usize,
    pub layout: Layout,
    pub page: u32,
    pub shape: Shape,
    pub cut: Cut,
}

impl Cell {
    pub fn name(self) -> String {
        format!("case-{:03}", self.index)
    }
}

pub fn matrix() -> Vec<(Layout, u32, Shape, Cut)> {
    let mut out = Vec::with_capacity(24);
    for layout in Layout::ALL {
        for page in model::PAGES {
            for shape in Shape::ALL {
                for cut in Cut::ALL {
                    out.push((layout, page, shape, cut));
                }
            }
        }
    }
    out
}

fn phase_named(a: &Path, b: &Path, issuer: &Path, cut: Cut) -> Result<Value> {
    let prior = a.join("prior/receipt.json").exists() && issuer.join("prior/accept.json").exists();
    let prepared = a.join("target/intent.json").exists()
        && issuer.join("target/proof.json").exists()
        && issuer.join("target/seal.json").exists()
        && issuer.join("target/record.json").exists();
    let vote1 = a.join("target/accept1.json").exists();
    let vote2 = b.join("target/accept2.json").exists();
    let reply = issuer.join("target/reply.json").exists();
    let matches = prior
        && prepared
        && match cut {
            Cut::Prepared => !vote1 && !vote2 && !reply,
            Cut::One => vote1 && !vote2 && !reply,
            Cut::Both => vote1 && vote2 && !reply,
            Cut::Reply => vote1 && vote2 && reply,
        };
    if !matches {
        return Err(format!("the {cut:?} cut did not leave its deterministic boundary").into());
    }
    Ok(json!({
        "prepared":prepared,"vote1":vote1,"vote2":vote2,"reachable_reply":reply
    }))
}

fn survivor(
    case_sha256: &str,
    owner: &Path,
    owner_prefix: &str,
    issuer: &Path,
    issuer_prefix: &str,
) -> Result<(BTreeMap<String, String>, String)> {
    let mut map = BTreeMap::from([("case.json".to_owned(), case_sha256.to_owned())]);
    for (dir, prefix) in [(owner, owner_prefix), (issuer, issuer_prefix)] {
        for (file, digest) in store::manifest(dir, &[])? {
            map.insert(format!("{prefix}/{file}"), digest);
        }
    }
    let sha = store::manifest_sha256(&map);
    Ok((map, sha))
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
    cell: &Cell,
    plan_sha256: &str,
    protocol_sha256: &str,
) -> Result<CaseOutcome> {
    let Cell {
        layout,
        page,
        shape,
        cut,
        ..
    } = *cell;
    let name = cell.name();
    let live = out.join("live");
    store::fresh(&live)?;
    store::ensure_dir(&live.join("vA"))?;
    store::ensure_dir(&live.join("vB"))?;
    let edits = fixture(shape.name(), BASE_SEED)?;
    let case = model::case_file(layout, page, plan_sha256, protocol_sha256, &edits);
    let case_bytes = serde_json::to_vec(&case)?;
    store::put(&live.join("case.json"), &case_bytes)?;
    let case_sha256 = sha256_hex(&case_bytes);

    let mut publisher = process::group_command(&[
        "publish",
        live.to_str().ok_or("non-utf8 path")?,
        layout.name(),
        cut.name(),
        shape.name(),
    ])?;
    let mut publisher_stderr = publisher.stderr.take().ok_or("publisher stderr")?;
    process::boundary(&mut publisher, &mut publisher_stderr)?;
    process::kill_group(publisher.id())?;
    let status = publisher.wait()?;
    if status.signal() != Some(9) {
        return Err(format!("publisher cut by {:?}, not SIGKILL", status.signal()).into());
    }
    let publisher_error = process::drain(&mut publisher_stderr)?;
    if !publisher_error.trim().is_empty() {
        return Err(format!("publisher wrote to stderr: {publisher_error}").into());
    }
    process::wait_gone(publisher.id())?;
    let observed_phase = phase_named(
        &live.join("vA"),
        &live.join("vB"),
        &live.join("issuer"),
        cut,
    )?;
    let publisher_record: Value = store::parse(&store::read(&live.join("publisher.json"))?)?;

    let retired = out.join("retired").join(&name);
    store::ensure_dir(&retired)?;
    rename(&live.join("vB"), &retired.join("ownerB"))?;
    rename(
        &live.join("publisher.json"),
        &retired.join("publisher.json"),
    )?;
    rename(
        &live.join("issuer/journal.jsonl"),
        &retired.join("publisher.jsonl"),
    )?;
    let (_, survivor_sha) = survivor(
        &case_sha256,
        &live.join("vA"),
        "ownerA",
        &live.join("issuer"),
        "issuer",
    )?;

    let mut recovery1 =
        process::group_command(&["recover", live.to_str().ok_or("non-utf8 path")?, "1"])?;
    let mut recovery1_stderr = recovery1.stderr.take().ok_or("recovery stderr")?;
    let mut stdout = BufReader::new(recovery1.stdout.take().ok_or("recovery stdout")?);
    let mut event = String::new();
    stdout.read_line(&mut event)?;
    if event.trim().is_empty() {
        return Err(format!(
            "first takeover failed: {}",
            process::drain(&mut recovery1_stderr)?
        )
        .into());
    }
    let recovery_event: Value = serde_json::from_str(&event)?;
    process::kill_group(recovery1.id())?;
    let recovery1_status = recovery1.wait()?;
    if recovery1_status.signal() != Some(9) {
        return Err("recovery 1 was not interrupted by SIGKILL".into());
    }
    let recovery1_error = process::drain(&mut recovery1_stderr)?;
    if !recovery1_error.trim().is_empty() {
        return Err(format!("recovery 1 wrote to stderr: {recovery1_error}").into());
    }
    process::wait_gone(recovery1.id())?;
    let recovery1_bytes = store::read(&live.join("recovery1.json"))?;
    rename(
        &live.join("recovery1.json"),
        &retired.join("recovery1.json"),
    )?;
    rename(&live.join("vA"), &retired.join("ownerA"))?;
    rename(&live.join("issuer"), &retired.join("issuer"))?;
    rename(&live.join("case.json"), &retired.join("case.json"))?;
    let remaining: Vec<String> = fs::read_dir(&live)?
        .map(|entry| entry.map(|item| item.file_name().to_string_lossy().to_string()))
        .collect::<std::result::Result<_, _>>()?;
    if remaining != vec![C.to_string()] {
        return Err(format!("live evidence is not C alone: {remaining:?}").into());
    }
    store::ensure_dir(&live.join(D))?;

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
    let outcome = reconstruct(out, cell)?;
    if outcome.row["survivor"]["sha256"] != json!(survivor_sha)
        || outcome.row["phase"] != observed_phase
        || outcome.row["publisher"]["phase"] != publisher_record["phase"]
        || outcome.row["recovery1"]["event"] != recovery_event["event"]
    {
        return Err("retired files differ from the observed failure boundary".into());
    }
    Ok(outcome)
}

pub fn reconstruct(out: &Path, cell: &Cell) -> Result<CaseOutcome> {
    let Cell {
        layout,
        page,
        shape,
        cut,
        ..
    } = *cell;
    let name = cell.name();
    let live = out.join("cases").join(&name);
    let retired = out.join("retired").join(&name);
    let case_bytes = store::read(&retired.join("case.json"))?;
    let case: model::CaseFile = store::parse(&case_bytes)?;
    model::check_case(
        &case,
        &sha256_hex(crate::PLAN),
        &sha256_hex(crate::PROTOCOL),
    )?;
    if case.layout != layout || case.page != page {
        return Err("case binding disagrees with the matrix position".into());
    }
    let case_sha256 = sha256_hex(&case_bytes);
    let intent: Intent = store::parse(&store::read(&live.join(C).join("target/intent.json"))?)?;
    let admitted = fixture(shape.name(), BASE_SEED)?;
    if intent.edits != admitted || intent.edits_sha256 != case.target.request.edits_sha256 {
        return Err("the durable intent is not this shape's admitted edit".into());
    }
    let observed_phase = phase_named(
        &retired.join("ownerA"),
        &retired.join("ownerB"),
        &retired.join("issuer"),
        cut,
    )?;
    let (survivor_map, survivor_sha) = survivor(
        &case_sha256,
        &retired.join("ownerA"),
        "ownerA",
        &retired.join("issuer"),
        "issuer",
    )?;
    let recovery1_bytes = store::read(&live.join("recovery1.json"))?;
    let recovery1: Value = store::parse(&recovery1_bytes)?;
    let recovery2_bytes = store::read(&live.join("recovery2.json"))?;
    let recovery2: Value = store::parse(&recovery2_bytes)?;
    let protected_bytes = store::read(&live.join(C).join("protected.json"))?;
    let protected: Protected = store::parse(&protected_bytes)?;
    let mut audit = Ledger::default();
    let scan = oracle::scan(&live, &mut audit)?;
    let fork_sha = crate::guard::audit_fork(&live, &case, &protected, &mut audit)?;
    let decided = recovery2["verdict"] == "Decided";
    let replay = recovery2["replay_positions"].as_u64().unwrap_or(u64::MAX);
    if recovery1["protected_sha256"] != json!(sha256_hex(&protected_bytes))
        || recovery1["case_sha256"] != json!(case_sha256)
        || recovery1["verdict"] != json!(protected.verdict)
        || recovery1["reason"] != json!(protected.reason)
        || protected.authorized
        || protected.layout != case.layout.name()
        || protected.page != case.page
    {
        return Err("protected evidence changed between interruption and takeover".into());
    }

    let mut work = {
        let (journal, _, _) = store::journal_totals(&retired.join("publisher.jsonl"))?;
        journal
    };
    let publisher_record: Value = store::parse(&store::read(&retired.join("publisher.json"))?)?;
    if let Some(record) = store::read_opt(&live.join(C).join("target/withdrawal.json"))? {
        let value: crate::record::Withdrawal = store::parse(&record)?;
        if decided && value.denied != "retired_grant" {
            return Err("withdrawal did not deny the late edit".into());
        }
    }
    let mut first: Ledger = serde_json::from_value(recovery1["ledger"].clone())?;
    first.write(recovery1_bytes.len());
    first.sync();
    work.merge(&first);
    let mut second: Ledger = serde_json::from_value(recovery2["ledger"].clone())?;
    second.write(recovery2_bytes.len());
    second.sync();
    work.merge(&second);
    work.writes += 1;
    work.bytes += store::read(&retired.join("publisher.json"))?.len() as u64;
    work.syncs += 1;

    let refence = match store::read_opt(&live.join(C).join("target/refence.json"))? {
        Some(bytes) => {
            let value: crate::record::Refence = store::parse(&bytes)?;
            json!(value)
        }
        None => Value::Null,
    };
    let checks = json!({
        "three_authorities_agree": scan.reference_sha256 == protected.target.body_sha256
            && scan.tree_sha256 == scan.reference_sha256
            && scan.image_sha256 == scan.reference_sha256
            && scan.answer_sha256 == protected.target.answer_sha256,
        "prior_and_fork": protected.feed[0].request_sha256 == case.prior.request.sha256()
            && protected.prior.body_sha256 == sha256_hex(&store::read(&live.join(C).join("prior/base.bin"))?),
        "intent_bound": protected.target.intent_sha256 == intent.edits_sha256,
        "replay_bounded": replay <= REPLAY_CAP,
        "log_replays_edits": layout != Layout::Log || !decided || recovery2["log_operations"] == intent.edits.len() as u64,
        "missing_not_miss": decided || recovery2["answer"]["kind"] == "Unknown",
        "exactly_once": decided == protected.possibly_chosen
            && (!decided
                || (live.join(C).join("target/reply.json").exists()
                    && live.join(D).join("target/reply.json").exists())),
        "feed_ordered": model::check_feed(
            &protected.feed,
            &case.prior.request,
            &protected.prior.seal_sha256,
            None,
        ).is_ok(),
        "withdrawal_failed_closed": !decided || recovery2["withdrawal_denied"] == "retired_grant",
        "stale_backup_fenced": !decided || recovery2["stale_backup_denied"] == "stale_grant",
        "single_survivor_not_authorization": !protected.authorized,
        "reprotected_before_release": !decided || protected.possibly_chosen,
        "retired_outside_view": recovery2["sources"]["owner_a"] == json!(false)
            && recovery2["sources"]["owner_b"] == json!(false)
            && recovery2["sources"]["issuer"] == json!(false),
        "no_label_access": recovery2["sources"]["generator"] == json!(0)
            && recovery1["sources"]["generator"] == json!(0),
        "b_not_rejection": cut.decides() == decided,
        "replacement_exact": decided
            && store::read(&live.join(D).join("target/accept_fresh.json")).is_ok()
            || !decided && !live.join(D).join("target/accept_fresh.json").exists(),
        "cut_observed": recovery2["verdict"] == if cut.decides() { json!("Decided") } else { json!("Unknown") },
    });
    let row = json!({
        "layout":layout.name(),
        "page":page,
        "shape":shape.name(),
        "cut":cut.name(),
        "case":name,
        "case_sha256":case_sha256,
        "live_sha256":store::manifest_sha256(&store::manifest(&live,&[])?),
        "retired_sha256":store::manifest_sha256(&store::manifest(&retired,&[])?),
        "private_fork_sha256":fork_sha,
        "phase":observed_phase,
        "publisher":{
            "signal":9,
            "phase":publisher_record["phase"],
            "opened_bytes":publisher_record["opened_bytes"],
            "replay":publisher_record["replay"],
        },
        "removals":{"owner_b":true,"owner_a":true,"issuer":true,"case_metadata":true},
        "survivor":{"sha256":survivor_sha,"files":survivor_map.len()},
        "recovery1":{
            "signal":9,
            "event":if protected.possibly_chosen {"protected"} else {"unknown"},
            "verdict":recovery1["verdict"],"reason":recovery1["reason"],
            "protected_sha256":recovery1["protected_sha256"],
            "votes":recovery1["votes"],
            "replay_positions":recovery1["replay_positions"],
        },
        "recovery2":{
            "verdict":recovery2["verdict"],"reason":recovery2["reason"],
            "answer":recovery2["answer"],"answer_sha256":recovery2["answer_sha256"],
            "feed_sha256":recovery2["feed_sha256"],
            "reply_sha256":recovery2["reply_sha256"],
            "replay_positions":replay,"replay_cap":REPLAY_CAP,
            "log_operations":recovery2["log_operations"],
            "snapshot":recovery2["snapshot"],
            "edits":recovery2["edits"],
        },
        "scan":{
            "answer":scan.answer,"answer_sha256":scan.answer_sha256,
            "reference_sha256":scan.reference_sha256,
            "tree_sha256":scan.tree_sha256,
            "image_sha256":scan.image_sha256,
            "prior_seal_sha256":scan.prior_seal_sha256,
            "target_seal_sha256":scan.seal_sha256,
            "feed_entries":scan.feed_entries,
        },
        "authorization":{
            "current":case.current,
            "withdrawal_denied":recovery2["withdrawal_denied"],
            "stale_backup_denied":recovery2["stale_backup_denied"],
            "current_fence_accepted":recovery2["current_fence_accepted"],
            "protected_authorized":protected.authorized,
            "refence":refence,
        },
        "checks":checks,
        "work":work,
        "audit":audit,
    });
    Ok(CaseOutcome { row })
}
