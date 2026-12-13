//! Read-only verification of the saved transcript against the actual files.

use crate::evidence::{self, C, D};
use crate::model::{self, Answer, CaseFile, Layout};
use crate::store::{self, Meter, Result};
use crate::{retry, runner};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

fn fail<T>(message: impl Into<String>) -> Result<T> {
    Err(Box::<dyn std::error::Error>::from(message.into()))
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

fn check_manifest(dir: &Path, claimed: &Value, skip: &[&str], label: &str) -> Result<()> {
    let actual = store::manifest(dir, skip)?;
    let claimed: BTreeMap<String, String> = serde_json::from_value(claimed.clone())?;
    if actual != claimed {
        let missing: Vec<&String> = claimed
            .keys()
            .filter(|key| !actual.contains_key(*key))
            .collect();
        let added: Vec<&String> = actual
            .keys()
            .filter(|key| !claimed.contains_key(*key))
            .collect();
        let modified: Vec<&String> = claimed
            .keys()
            .filter(|key| {
                actual
                    .get(*key)
                    .is_some_and(|digest| claimed[*key] != *digest)
            })
            .collect();
        return fail(format!(
            "{label} changed: missing {missing:?}, added {added:?}, modified {modified:?}"
        ));
    }
    Ok(())
}

fn verify_case(study: &Path, name: &str, row: &Value, transcript: &Value) -> Result<()> {
    let case_dir = study.join("cases").join(name);
    let retired = study.join("retired").join(name);
    check_manifest(
        &case_dir,
        &transcript["files"],
        &["transcript.json"],
        "case files",
    )?;
    check_manifest(&retired, &transcript["retired"], &[], "retired files")?;
    let case_bytes = store::read(&case_dir.join(C).join("case.json"))?;
    if sha256_hex(&case_bytes) != row["case_sha256"].as_str().unwrap_or_default() {
        return fail("case binding changed");
    }
    let case: CaseFile = serde_json::from_slice(&case_bytes)?;
    if forbidden_key(&serde_json::from_slice::<Value>(&case_bytes)?) {
        return fail("a stop label is exposed in the case binding");
    }
    if case.layout.name() != row["layout"].as_str().unwrap_or_default() || model::K != case.k {
        return fail("case layout or width disagrees with the row");
    }

    let protected_bytes = store::read(&case_dir.join(C).join("protected.json"))?;
    let protected: evidence::Protected = serde_json::from_slice(&protected_bytes)?;
    let mut meter = Meter::new(None)?;
    let replacement = case_dir.join(D);
    let decided = matches!(row["cut"].as_str(), Some("One" | "Both" | "Reply"));
    if protected.possibly_chosen != decided
        || protected.target.reply_uncertain != (row["cut"] == "Reply")
        || evidence::check_prior(&replacement, &replacement, &case, &mut meter)?.1
            != protected.prior
        || store::read(&replacement.join("case.json"))? != case_bytes
    {
        return fail("retired vote state or prior reply changed");
    }
    let retried = retry::lookup(&case_dir, &case.target.activation, &mut meter)?;
    if retried.is_some() != decided {
        return fail("private or missing retry result");
    }
    if let Some(proposal_bytes) = store::read_opt(&retired.join("issuer/target_proposal.json"))? {
        let proposal: Value = serde_json::from_slice(&proposal_bytes)?;
        let issuer = proposal["issuer_root_sha256"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        match case.layout {
            Layout::Joined => {
                if proposal["owner_a_compact"] != json!(issuer)
                    || proposal["owner_b_compact"] != json!(issuer)
                {
                    return fail("joined compact roots disagree with the issuer root");
                }
            }
            Layout::Local => {
                if !proposal["owner_a_compact"].is_null() || !proposal["owner_b_compact"].is_null()
                {
                    return fail("local publication smuggled owner roots to the issuer");
                }
            }
            Layout::Resident => {
                if proposal["pin_root_sha256"] != json!(issuer)
                    || proposal["pin_policy"] != json!(model::PRIOR_POLICY)
                {
                    return fail("resident pin root or policy changed");
                }
            }
        }
        if let Some(frame_bytes) = store::read_opt(&retired.join("ownerA/target/frame.json"))? {
            let frame: crate::owner::FrameRecord = serde_json::from_slice(&frame_bytes)?;
            if frame.root_sha256 != issuer {
                return fail("surviving owner root disagrees with the issuer proposal");
            }
        }
    }
    let recovery1_bytes = store::read(&case_dir.join("recovery1.json"))?;
    let recovery1: Value = serde_json::from_slice(&recovery1_bytes)?;
    if sha256_hex(&recovery1_bytes)
        != transcript["recovery1"]["sha256"]
            .as_str()
            .unwrap_or_default()
        || sha256_hex(&protected_bytes)
            != recovery1["protected_sha256"].as_str().unwrap_or_default()
        || recovery1["b_treated_as_rejection"] != serde_json::Value::Bool(false)
        || transcript["recovery1"]["report"] != recovery1
    {
        return fail("protected evidence or missing-owner handling changed");
    }
    if protected.authorized {
        return fail("protected evidence claims authorization");
    }
    let recovery2_bytes = store::read(&case_dir.join("recovery2.json"))?;
    let recovery2: Value = serde_json::from_slice(&recovery2_bytes)?;
    if sha256_hex(&recovery2_bytes)
        != transcript["recovery2"]["sha256"]
            .as_str()
            .unwrap_or_default()
        || recovery2["replay_positions"].as_u64().unwrap_or(u64::MAX) > model::REPLAY_CAP
        || transcript["recovery2"]["report"] != recovery2
        || transcript["scan"] != recovery2["answer"]
        || recovery2["retry_stable"] != true
        || recovery2["changed_retry_denied"] != true
        || recovery2["prior_replicated"] != true
        || recovery2["exactly_once"] != decided
        || recovery2["replay_positions"] != 1 + u64::from(decided)
        || recovery2["ledger"]["replay_positions"] != recovery2["replay_positions"]
        || recovery1["ledger"]["replay_positions"] != 1 + u64::from(row["cut"] != "Assembly")
    {
        return fail("recovery 2 transcript changed or replay exceeds the control");
    }
    let (prior_packets, prior_record) =
        evidence::verified(&case_dir.join(C), "prior", case.prior.generation, None)?;
    if prior_packets.len() != model::K || prior_record.body_sha256 != protected.prior.body_sha256 {
        return fail("prior evidence changed");
    }
    let entries: Vec<model::FeedEntry> = serde_json::from_value(recovery2["feed"].clone())?;
    let target = (entries.len() > 1).then_some(&case.target.activation);
    model::check_feed(&entries, &case.prior.activation, target)?;
    if model::feed_sha256(&entries) != recovery2["feed_sha256"].as_str().unwrap_or_default() {
        return fail("ordered feed digest changed");
    }
    if entries[0].root_sha256 != prior_record.root_sha256 {
        return fail("previous acknowledged state was not preserved");
    }
    if entries[0].epoch != case.prior.activation.epoch
        || entries[0].policy != case.prior.activation.policy
        || (entries.len() > 1
            && (entries[1].epoch != case.current_epoch || entries[1].policy != case.current_policy))
    {
        return fail("feed epoch or policy moved outside the current authorization");
    }

    if recovery2["verdict"] == "Decided" {
        let (packets, record) =
            evidence::verified(&case_dir.join(C), "target", case.target.generation, None)?;
        let (d_packets, d_record) =
            evidence::verified(&case_dir.join(D), "target", case.target.generation, None)?;
        if packets != d_packets || record.root_sha256 != d_record.root_sha256 {
            return fail("replacement does not reproduce the protected bytes");
        }
        let rooted = model::root_packets(case.target.generation, &packets)?;
        let answer = model::packets_answer(&packets);
        if serde_json::to_value(&answer)? != recovery2["answer"]
            || recovery2["answer_sha256"]
                != serde_json::Value::String(sha256_hex(&serde_json::to_vec(&answer)?))
            || recovery2["verdict"] != "Decided"
            || recovery2["fresh_quorum"] != serde_json::Value::Bool(true)
            || recovery2["replacement_used"] != serde_json::Value::Bool(true)
            || recovery2["single_survivor_authorized"] != serde_json::Value::Bool(false)
        {
            return fail("decided recovery claims disagree with a direct reconstruction");
        }
        if entries.len() != 2 || entries[1].root_sha256 != record.root_sha256 {
            return fail("target is missing from the ordered feed");
        }
        let reply = store::read(&case_dir.join(C).join("target/reply.json"))?;
        if retried.as_ref() != Some(&reply)
            || store::read(&replacement.join("target/reply.json"))? != reply
            || store::read_opt(&retired.join("issuer/target_reply.json"))?
                .as_ref()
                .map(|r| sha256_hex(r))
                != protected.reply_sha256
        {
            return fail("reachable reply changed during replacement");
        }
        let reply_value: Value = serde_json::from_slice(&reply)?;
        if reply_value["activation_sha256"]
            != serde_json::Value::String(case.target.activation.sha256())
            || reply_value["root_sha256"] != serde_json::Value::String(rooted.root_sha256())
            || reply_value["answer"] != serde_json::to_value(&answer)?
            || sha256_hex(&reply) != recovery2["reply_sha256"].as_str().unwrap_or_default()
        {
            return fail("reply is not the exact reauthorized answer");
        }
        if case.layout == Layout::Resident {
            for owner in [C, D] {
                let pin = store::parse(&store::read(
                    &case_dir.join(owner).join("target/retired_pin.json"),
                )?)?;
                evidence::check_pin(&pin, &record)?;
                if case_dir.join(owner).join("target/pin.json").exists()
                    || !case_dir
                        .join(owner)
                        .join("target/retired_pin.json")
                        .exists()
                {
                    return fail("resident pin cleanup is incomplete");
                }
            }
        }
        match case.layout {
            Layout::Joined => {
                let compact: Value = serde_json::from_slice(&store::read(
                    &case_dir.join(C).join("target/compact2.json"),
                )?)?;
                if compact["compact_compared"] != serde_json::Value::Bool(true)
                    || compact["issuer_root_sha256"]
                        != serde_json::Value::String(rooted.root_sha256())
                {
                    return fail("joined compact comparison is missing");
                }
            }
            Layout::Local => {
                for owner in [C, D] {
                    let gate: Value = serde_json::from_slice(&store::read(
                        &case_dir.join(owner).join("target/gate2.json"),
                    )?)?;
                    if gate["local_compare"] != serde_json::Value::Bool(true)
                        || gate["issuer_root_sha256"]
                            != serde_json::Value::String(rooted.root_sha256())
                    {
                        return fail("local owner gate is missing");
                    }
                }
            }
            Layout::Resident => {
                let rebind: Value = serde_json::from_slice(&store::read(
                    &case_dir.join(C).join("target/rebind2.json"),
                )?)?;
                if rebind["current_reauthorization"] != serde_json::Value::Bool(true)
                    || rebind["generation"] != serde_json::json!(case.target.generation)
                {
                    return fail("resident rebind is missing");
                }
            }
        }
        if serde_json::to_value(&answer)? != transcript["scan"] {
            return fail("transcript scan answer changed");
        }
    } else {
        if protected.target.accepted
            || protected.verdict != "Unknown"
            || recovery2["verdict"] != "Unknown"
        {
            return fail("unknown verdict grew an acceptance");
        }
        if case_dir.join(C).join("target/accept2.json").exists()
            || case_dir.join(D).join("target/accept2.json").exists()
        {
            return fail("a pre-vote case was published on takeover");
        }
        let expected = Answer::unknown(&protected.reason);
        if serde_json::to_value(&expected)? != recovery2["answer"] || entries.len() != 1 {
            return fail("fail-closed outcome changed");
        }
        if recovery2["no_invented_publication"] != serde_json::Value::Bool(true) {
            return fail("fail-closed publication claim changed");
        }
    }
    if case.layout == Layout::Resident && recovery2["verdict"] == "Unknown" {
        if case_dir.join(C).join("target/pin.json").exists() {
            return fail("an unpublished resident pin was left live");
        }
        if case_dir.join(C).join("target/frame.json").exists()
            && (!case_dir.join(C).join("target/retired_pin.json").exists()
                || !case_dir.join(C).join("target/cleanup.json").exists())
        {
            return fail("an unpublished resident pin was not cleaned up");
        }
    }
    let checks = &transcript["checks"];
    for key in [
        "independent_scan",
        "scan_matches_generator",
        "missing_not_miss",
        "seam_only",
        "empty_complete",
        "previous_ack_preserved",
        "replay_bounded",
        "single_survivor_not_authorization",
        "reprotected_before_release",
        "no_invented_publication",
        "b_not_rejection",
        "stop_labels_hidden",
        "generator_free",
        "originals_inaccessible",
    ] {
        if checks[key] != serde_json::Value::Bool(true) {
            return fail(format!("check {key} is not true"));
        }
    }
    Ok(())
}

pub fn run(study: &Path) -> Result<()> {
    let report: Value = match serde_json::from_slice(&store::read(&study.join("report.json"))?) {
        Ok(value) => value,
        Err(error) => {
            println!(
                "{}",
                serde_json::json!({"schema":"qoredb-ingress/verify/v1","ok":false,"error":error.to_string()})
            );
            std::process::exit(1);
        }
    };
    let result = check(study, &report);
    match result {
        Ok(()) => {
            println!(
                "{}",
                serde_json::json!({"schema":"qoredb-ingress/verify/v1","ok":true,"cells":report["rows"].as_array().map(Vec::len).unwrap_or(0)})
            );
            Ok(())
        }
        Err(error) => {
            println!(
                "{}",
                serde_json::json!({"schema":"qoredb-ingress/verify/v1","ok":false,"error":error.to_string()})
            );
            std::process::exit(1);
        }
    }
}

fn check(study: &Path, report: &Value) -> Result<()> {
    if report["schema"] != "qoredb-ingress/recovery/v1"
        || report["qualification_evidence"] != serde_json::Value::Bool(false)
        || report["plan_sha256"] != sha256_hex(crate::PLAN)
        || report["protocol_sha256"] != sha256_hex(crate::PROTOCOL)
    {
        return fail("report header changed");
    }
    if report["controls"]["all_held"] != serde_json::Value::Bool(true) {
        return fail("controls are not all held");
    }
    let rows = report["rows"].as_array().ok_or("missing rows")?;
    if rows.len() != 30 {
        return fail("row count is not 30");
    }
    let controls = crate::controls::report()?;
    if serde_json::from_slice::<Value>(&store::read(&study.join("controls.json"))?)? != controls {
        return fail("stored controls changed");
    }
    let mut outcomes = Vec::new();
    for (i, (layout, cut, shape)) in runner::matrix().into_iter().enumerate() {
        let row = &rows[i];
        let name = row["case"].as_str().ok_or("row without case")?;
        if name != format!("case-{i:03}")
            || row["layout"] != layout.name()
            || row["cut"] != cut.name()
            || row["shape"] != shape.name()
        {
            return fail("wrong matrix position");
        }
        let transcript: Value = serde_json::from_slice(&store::read(
            &study.join("cases").join(name).join("transcript.json"),
        )?)?;
        if transcript["case_sha256"] != row["case_sha256"]
            || transcript["layout"] != row["layout"]
            || transcript["cut"] != row["cut"]
            || transcript["shape"] != row["shape"]
        {
            return fail(format!("{name} transcript header changed"));
        }
        verify_case(study, name, row, &transcript).map_err(|error| format!("{name}: {error}"))?;
        let (outcome, expected) = runner::reconstruct(study, i, layout, cut, shape)?;
        if *row != outcome.row || transcript != expected {
            return fail(format!("{name} transcript or work changed"));
        }
        outcomes.push(outcome);
    }
    if crate::driver::assemble(outcomes, controls)? != *report {
        return fail("reconstructed matrix, pairs, work or coverage changed");
    }
    Ok(())
}
