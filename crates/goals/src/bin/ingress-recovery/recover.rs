//! Recovery: re-protect one survivor, then take over from C plus a replacement.

use crate::evidence::{self, C, D};
use crate::model::{self, CaseFile, FeedEntry, Layout};
use crate::owner::{self, Accept, FrameRecord, Pin};
use crate::retry;
use crate::store::{self, Meter, Result};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::ingress::Summary;
use serde_json::json;
use std::io::{self, Read, Write};
use std::path::Path;

pub fn child(dir: &Path, stage: &str) -> Result<()> {
    match stage {
        "1" => first(dir),
        "2" => taken_over(dir),
        _ => Err("unknown recovery stage".into()),
    }
}

fn first(dir: &Path) -> Result<()> {
    let mut meter = Meter::new(None)?;
    let case_bytes = meter.read(&dir.join("case.json"))?;
    let case: CaseFile = serde_json::from_slice(&case_bytes)?;
    model::validate_case(&case)?;
    if dir.join("vB").exists() {
        return Err("owner B was not removed before recovery".into());
    }
    let (prior_packets, prior) =
        evidence::check_prior(&dir.join("vA"), &dir.join("issuer"), &case, &mut meter)?;
    if prior_packets.len() != model::K {
        return Err("prior evidence is incomplete".into());
    }
    let a = dir.join("vA");
    let record: Option<FrameRecord> = if a.join("target/frame.json").exists() {
        Some(evidence::verified(&a, "target", case.target.generation, Some(&mut meter))?.1)
    } else {
        None
    };
    let accept: Option<Accept> = meter
        .read_opt(&a.join("target/accept.json"))?
        .as_deref()
        .map(store::parse)
        .transpose()?;
    if accept.is_some() && record.is_none()
        || accept.is_none() && dir.join("issuer/target_reply.json").exists()
    {
        return Err("missing frame or vote under reachable evidence".into());
    }
    let packets = evidence::frame_files(&dir.join("vA"), "target", Some(&mut meter))?;
    let partial = packets
        .iter()
        .filter(|packet| packet.len() == model::WIDTH)
        .count();
    let mut target = evidence::TargetEvidence {
        complete: record.is_some(),
        accepted: accept.is_some(),
        packets: packets.len(),
        partial_packets: partial,
        ..evidence::TargetEvidence::default()
    };
    let mut reply: Option<Vec<u8>> = None;
    let (verdict, reason);
    if let (Some(record), Some(accept)) = (&record, &accept) {
        retry::proposal(&case, record, accept)?;
        evidence::check_proposal(dir, &case, &record.root_sha256, Some(&mut meter))?;
        reply = evidence::uncertain_reply(dir, &case, record, &packets, Some(&mut meter))?;
        target.root = Some(record.root);
        target.root_sha256 = Some(record.root_sha256.clone());
        target.body_sha256 = Some(record.body_sha256.clone());
        target.accept_sha256 = Some(sha256_hex(&serde_json::to_vec(accept)?));
        target.reply_sha256 = reply.as_ref().map(|bytes| sha256_hex(bytes));
        target.reply_uncertain = reply.is_some();
        target.pin_policy = accept.pin_policy;
        verdict = "PossiblyChosen";
        reason = if reply.is_some() {
            "uncertain_reply_possibly_chosen"
        } else {
            "single_acceptance_possibly_chosen"
        };
    } else if let Some(record) = &record {
        let rooted = model::root_packets(case.target.generation, &packets)?;
        if !record.complete || record.root != rooted.root || partial != model::K {
            return Err("readiness evidence is not a complete projection".into());
        }
        evidence::check_proposal(dir, &case, &record.root_sha256, Some(&mut meter))?;
        target.root = Some(record.root);
        target.root_sha256 = Some(record.root_sha256.clone());
        target.body_sha256 = Some(record.body_sha256.clone());
        verdict = "Unknown";
        reason = "ready_before_vote";
    } else {
        verdict = "Unknown";
        reason = "assembly_incomplete";
    }

    let c = dir.join(C);
    store::fresh(&c)?;
    meter.put(&c.join("case.json"), &case_bytes)?;
    evidence::copy_packets(&dir.join("vA"), "prior", &c, &mut meter)?;
    for file in ["prior/frame.json", "prior/accept.json"] {
        meter.copy(&a.join(file), &c.join(file))?;
    }
    for file in ["prior_ack.json", "prior_reply.json"] {
        meter.copy(&dir.join("issuer").join(file), &c.join(file))?;
    }
    meter.put(&c.join("prior/evidence.json"), &serde_json::to_vec(&prior)?)?;
    evidence::copy_packets(&dir.join("vA"), "target", &c, &mut meter)?;
    if let Some(accept) = &accept {
        meter.put(&c.join("target/accept.json"), &serde_json::to_vec(accept)?)?;
    }
    let pin: Option<Pin> = meter
        .read_opt(&a.join("target/pin.json"))?
        .as_deref()
        .map(store::parse)
        .transpose()?;
    if pin.is_some() != (case.layout.pinned() && record.is_some()) {
        return Err("pin missing or unexpected".into());
    }
    if let Some(pin) = pin {
        evidence::check_pin(&pin, record.as_ref().ok_or("missing pin frame")?)?;
        meter.put(&c.join("target/pin.json"), &serde_json::to_vec(&pin)?)?;
        target.pin_policy = Some(pin.policy);
    }
    if let Some(reply) = &reply {
        meter.put(&c.join("target/reply.json"), reply)?;
    }
    if let Some(record) = &record {
        meter.put(&c.join("target/frame.json"), &serde_json::to_vec(record)?)?;
    }
    let protected = evidence::Protected {
        schema: "qoredb-ingress/protected/v1".into(),
        layout: case.layout.name().into(),
        verdict: verdict.into(),
        reason: reason.into(),
        possibly_chosen: verdict == "PossiblyChosen",
        authorized: false,
        prior: prior.clone(),
        target: target.clone(),
        feed: vec![evidence::prior_entry(&prior)],
        reply_sha256: target.reply_sha256.clone(),
    };
    let protected_bytes = serde_json::to_vec(&protected)?;
    meter.put(&c.join("protected.json"), &protected_bytes)?;
    if retry::lookup(dir, &case.target.activation, &mut meter)?.is_some() {
        return Err("private evidence released a reply".into());
    }
    meter.ledger.replay_positions = 1 + u64::from(record.is_some());
    meter.mark("protected", 1)?;
    let report = json!({
        "schema":"qoredb-ingress/recovery1/v1",
        "verdict":verdict,
        "reason":reason,
        "protected_sha256":sha256_hex(&protected_bytes),
        "case_sha256":sha256_hex(&case_bytes),
        "single_acceptance":accept.is_some(),
        "b_absent":true,
        "b_treated_as_rejection":false,
        "sources":{
            "owner_a":true,"owner_b":false,"issuer_metadata":true,
            "issuer_packets":0,"retired":0,"generator":0,"expected":0,
            "client_oracle":0
        },
        "ledger":meter.ledger,
    });
    store::put(&dir.join("recovery1.json"), &serde_json::to_vec(&report)?)?;
    writeln!(
        io::stdout(),
        "{}",
        json!({"event": if protected.possibly_chosen {"protected"} else {"unknown"}})
    )?;
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_to_string(&mut line)?;
    Err("recovery crossed its scope boundary uncut".into())
}

fn replacement(dir: &Path, case: &CaseFile, meter: &mut Meter) -> Result<()> {
    let d = dir.join(D);
    evidence::copy_packets(&dir.join(C), "target", &d, meter)?;
    let (_, target_record) =
        evidence::verified(&dir.join(C), "target", case.target.generation, Some(meter))?;
    evidence::write_record(&d, "target", &target_record, meter)?;
    if case.layout.pinned() {
        let pin = evidence::read_pin(&dir.join(C), meter)?;
        evidence::check_pin(&pin, &target_record)?;
        meter.put(&d.join("target/pin.json"), &serde_json::to_vec(&pin)?)?;
    }
    Ok(())
}

fn requalify(
    dir: &Path,
    case: &CaseFile,
    root: &Summary,
    pin_policy: Option<u64>,
    meter: &mut Meter,
) -> Result<()> {
    let root_sha = owner::root_sha256(root);
    match case.layout {
        Layout::Joined => {
            let d =
                evidence::verified(&dir.join(D), "target", case.target.generation, Some(meter))?.1;
            if d.root_sha256 != root_sha {
                return Err("joined compact roots disagree on takeover".into());
            }
            let proposal = json!({
                "schema":"qoredb-ingress/compact/v1",
                "layout":"Joined",
                "issuer_root_sha256":root_sha,
                "owner_c_compact":root_sha,
                "owner_d_compact":d.root_sha256,
                "compact_compared":true,
            });
            meter.put(
                &dir.join(C).join("target/compact2.json"),
                &serde_json::to_vec(&proposal)?,
            )?;
        }
        Layout::Local => {
            for owner in [C, D] {
                let (_, record) = evidence::verified(
                    &dir.join(owner),
                    "target",
                    case.target.generation,
                    Some(meter),
                )?;
                record.root.require(root)?;
                let gate = json!({
                    "schema":"qoredb-ingress/local-gate/v1",
                    "owner":owner,
                    "issuer_root_sha256":root_sha,
                    "owner_root_sha256":record.root_sha256,
                    "local_compare":true,
                });
                meter.put(
                    &dir.join(owner).join("target/gate2.json"),
                    &serde_json::to_vec(&gate)?,
                )?;
            }
        }
        Layout::Resident => {
            for site in [C, D] {
                let pin = evidence::read_pin(&dir.join(site), meter)?;
                let (_, record) = evidence::verified(
                    &dir.join(site),
                    "target",
                    case.target.generation,
                    Some(meter),
                )?;
                evidence::check_pin(&pin, &record)?;
                pin.root.require(root)?;
                model::guard_activation(
                    &case.target.activation,
                    &case.target.activation,
                    case.current_policy,
                    case.current_epoch,
                    &case.authorized_actors,
                    Some(pin.generation),
                )?;
            }
            let rebind = json!({
                "schema":"qoredb-ingress/rebind/v1",
                "pin_policy":pin_policy,
                "current_policy":case.current_policy,
                "generation":case.target.generation,
                "order":case.target.activation.order,
                "current_reauthorization":true,
            });
            meter.put(
                &dir.join(C).join("target/rebind2.json"),
                &serde_json::to_vec(&rebind)?,
            )?;
        }
    }
    meter.mark("requalified", 1)?;
    Ok(())
}

fn taken_over(dir: &Path) -> Result<()> {
    let mut meter = Meter::new(None)?;
    let (case, protected, _) = evidence::read_protected(dir, &mut meter)?;
    model::check_feed(&protected.feed, &case.prior.activation, None)?;
    retry::prior(dir, &case, &protected, &mut meter)?;
    let (answer, feed, reply_bytes, replay) = if protected.verdict == "Unknown" {
        if protected.target.accepted {
            return Err("an unknown verdict carries an acceptance".into());
        }
        if case.layout.pinned() && dir.join(C).join("target/pin.json").exists() {
            meter.copy(
                &dir.join(C).join("target/pin.json"),
                &dir.join(C).join("target/retired_pin.json"),
            )?;
            std::fs::remove_file(dir.join(C).join("target/pin.json"))?;
            let cleanup = json!({"schema":"qoredb-ingress/cleanup/v1","pins_released":1,"retained":"retired_pin","published":false});
            meter.put(
                &dir.join(C).join("target/cleanup.json"),
                &serde_json::to_vec(&cleanup)?,
            )?;
            meter.mark("pin_cleanup", 1)?;
        }
        (
            model::Answer::unknown(&protected.reason),
            protected.feed.clone(),
            None,
            1u64,
        )
    } else {
        let (packets, record) = evidence::verified(
            &dir.join(C),
            "target",
            case.target.generation,
            Some(&mut meter),
        )?;
        let vote = meter.read(&dir.join(C).join("target/accept.json"))?;
        let accept: Accept = store::parse(&vote)?;
        retry::proposal(&case, &record, &accept)?;
        retry::commitment(&protected, &record, &vote)?;
        let rooted = model::root_packets(case.target.generation, &packets)?;
        let existing = meter.read_opt(&dir.join(C).join("target/reply.json"))?;
        if existing.as_ref().map(|bytes| sha256_hex(bytes)) != protected.reply_sha256
            || existing.is_some() && existing != Some(retry::reply(&case, &record, &packets)?)
        {
            return Err("reachable reply changed before takeover".into());
        }
        let pin_generation = if case.layout.pinned() {
            Some(evidence::read_pin(&dir.join(C), &mut meter)?.generation)
        } else {
            None
        };
        model::guard_activation(
            &case.target.activation,
            &case.target.activation,
            case.current_policy,
            case.current_epoch,
            &case.authorized_actors,
            pin_generation,
        )?;
        replacement(dir, &case, &mut meter)?;
        let (d_packets, d_record) = evidence::verified(
            &dir.join(D),
            "target",
            case.target.generation,
            Some(&mut meter),
        )?;
        if d_record.root_sha256 != record.root_sha256 || d_packets != packets {
            return Err("replacement did not reproduce the exact bytes".into());
        }
        let pin_policy = pin_generation.map(|_| model::PRIOR_POLICY);
        requalify(dir, &case, &rooted.root, pin_policy, &mut meter)?;
        let body_sha = record.body_sha256.clone();
        evidence::final_accept(
            dir,
            (0, false),
            &case,
            &rooted.root,
            &body_sha,
            pin_policy,
            &mut meter,
        )?;
        if retry::lookup(dir, &case.target.activation, &mut meter)?.is_some() {
            return Err("single replacement acceptance released a reply".into());
        }
        evidence::final_accept(
            dir,
            (1, true),
            &case,
            &rooted.root,
            &body_sha,
            pin_policy,
            &mut meter,
        )?;
        let target_entry = FeedEntry {
            seq: 2,
            object: case.target.activation.object,
            generation: case.target.activation.generation,
            root_sha256: record.root_sha256.clone(),
            activation_sha256: case.target.activation.sha256(),
            policy: case.current_policy,
            epoch: case.current_epoch,
        };
        let feed = vec![protected.feed[0].clone(), target_entry];
        model::check_feed(&feed, &case.prior.activation, Some(&case.target.activation))?;
        let answer = model::packets_answer(&packets);
        let reply = retry::lookup(dir, &case.target.activation, &mut meter)?
            .ok_or("fresh pair did not authorize")?;
        meter.put(&dir.join(C).join("target/reply.json"), &reply)?;
        meter.put(&dir.join(D).join("target/reply.json"), &reply)?;
        if case.layout.pinned() {
            for owner in [C, D] {
                meter.copy(
                    &dir.join(owner).join("target/pin.json"),
                    &dir.join(owner).join("target/retired_pin.json"),
                )?;
                std::fs::remove_file(dir.join(owner).join("target/pin.json"))?;
            }
            let cleanup = json!({"schema":"qoredb-ingress/cleanup/v1","pins_released":2,"retained":"retired_pin"});
            meter.put(
                &dir.join(C).join("target/cleanup.json"),
                &serde_json::to_vec(&cleanup)?,
            )?;
            meter.mark("pin_cleanup", 2)?;
        }
        (answer, feed, Some(reply), 2u64)
    };
    let feed_sha256 = model::feed_sha256(&feed);
    let reply_sha256 = reply_bytes.as_ref().map(|bytes| sha256_hex(bytes));
    let answer_bytes = serde_json::to_vec(&answer)?;
    let retry_stable = retry::lookup(dir, &case.target.activation, &mut meter)? == reply_bytes;
    let mut changed = case.target.activation.clone();
    changed.retry = sha256_hex(b"changed retry");
    if !retry_stable
        || !matches!(retry::lookup(dir,&changed,&mut meter),Err(e) if e.to_string()=="changed_intent")
    {
        return Err("retry returned a different result or admitted a changed intent".into());
    }
    meter.ledger.replay_positions = replay;
    let report = json!({
        "schema":"qoredb-ingress/recovery2/v1",
        "verdict": if protected.verdict == "Unknown" { "Unknown" } else { "Decided" },
        "reason":protected.reason,
        "answer":answer,
        "answer_sha256":sha256_hex(&answer_bytes),
        "feed":feed,
        "feed_sha256":feed_sha256,
        "feed_ordered":true,
        "previous_ack_preserved":true,
        "reply_sha256":reply_sha256,
        "reply_uncertain":protected.target.reply_uncertain,
        "retry_stable":retry_stable,
        "changed_retry_denied":true,
        "prior_replicated":true,
        "exactly_once": protected.verdict != "Unknown" && feed.len() == 2,
        "fresh_quorum": protected.verdict != "Unknown",
        "single_survivor_authorized":false,
        "reprotected_before_release": protected.verdict != "Unknown",
        "no_invented_publication": protected.verdict == "Unknown",
        "replacement_used": protected.verdict != "Unknown",
        "replay_positions":replay,
        "replay_cap":model::REPLAY_CAP,
        "sources":{
            "c":true,"replacement":protected.verdict != "Unknown","owner_a":false,
            "owner_b":false,"issuer":false,"retired":0,"generator":0,"expected":0,
            "client_oracle":0
        },
        "ledger":meter.ledger,
    });
    let bytes = serde_json::to_vec(&report)?;
    store::put(&dir.join("recovery2.json"), &bytes)?;
    println!("{}", String::from_utf8(bytes)?);
    Ok(())
}
