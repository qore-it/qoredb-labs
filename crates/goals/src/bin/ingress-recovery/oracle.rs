//! Independent scan of the surviving files; no generator or recovery state.

use crate::evidence::{self, C, D};
use crate::model::{self, Answer, CaseFile, Shape};
use crate::store::{Ledger, Meter, Result};
use qoredb_goals::canonical::sha256_hex;
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

#[derive(Clone, Debug, Serialize)]
pub struct Scan {
    pub verdict: String,
    pub answer: Answer,
    pub answer_sha256: String,
    pub feed_entries: usize,
    pub feed_sha256: String,
    pub target_root_sha256: Option<String>,
    pub prior_root_sha256: String,
    pub complete_target: bool,
    pub accepted_target: bool,
    pub previous_ack_preserved: bool,
    pub matches_recovery: bool,
    pub matches_generator: bool,
    pub seam_only: bool,
    pub empty_complete: bool,
    pub packet_counts: Vec<u32>,
    pub ledger: Ledger,
}

fn feed_check(case: &CaseFile, feed: &Value) -> Result<(usize, String)> {
    let entries: Vec<model::FeedEntry> = serde_json::from_value(feed.clone())?;
    let target = (entries.len() > 1).then_some(&case.target.activation);
    model::check_feed(&entries, &case.prior.activation, target)?;
    Ok((entries.len(), model::feed_sha256(&entries)))
}

pub fn scan(case_dir: &Path, shape: Shape, expected: &Answer, ledger: &mut Ledger) -> Result<Scan> {
    let mut meter = Meter::new(None)?;
    let (case, protected, _) = evidence::read_protected(case_dir, &mut meter)?;
    let recovery: Value = serde_json::from_slice(&meter.read(&case_dir.join("recovery2.json"))?)?;
    let (_, prior_record) = evidence::verified(
        &case_dir.join(C),
        "prior",
        case.prior.generation,
        Some(&mut meter),
    )?;
    let decided = recovery["verdict"] == "Decided";
    let feed_value = if decided {
        recovery["feed"].clone()
    } else {
        serde_json::to_value(&protected)?
            .get("feed")
            .cloned()
            .ok_or("no feed")?
    };
    let (entries, feed_sha) = feed_check(&case, &feed_value)?;
    let mut packet_counts = Vec::new();
    let answer;
    let target_root_sha256;
    let complete_target;
    let seam_only;
    let empty_complete;
    if decided {
        let (target_packets, target_record) = evidence::verified(
            &case_dir.join(C),
            "target",
            case.target.generation,
            Some(&mut meter),
        )?;
        let d_packets = evidence::frame_files(&case_dir.join(D), "target", Some(&mut meter))?;
        let target_root = model::root_packets(case.target.generation, &target_packets)?;
        let d_root = model::root_packets(case.target.generation, &d_packets)?;
        if d_root.root != target_root.root || d_packets != target_packets {
            return Err("replacement files disagree with the protected files".into());
        }
        answer = model::packets_answer(&target_packets);
        target_root_sha256 = Some(target_root.root_sha256().clone());
        complete_target = target_packets.len() == model::K;
        for packet in &target_packets {
            packet_counts.push(model::offsets(packet).len() as u32);
        }
        seam_only = if shape == Shape::Seam {
            let found = model::offsets(&model::concat(&target_packets).ok_or("incomplete")?);
            packet_counts.iter().all(|count| *count == 0)
                && found.len() == model::K - 1
                && found.iter().all(|offset| {
                    let boundary = (*offset as usize) + 2;
                    boundary.is_multiple_of(model::WIDTH)
                        && (model::WIDTH..model::BODY_BYTES).contains(&boundary)
                })
        } else {
            true
        };
        empty_complete = shape != Shape::Empty
            || (target_packets.len() == model::K && answer.count() == Some(0));
        if recovery["answer"] != serde_json::to_value(&answer)?
            || recovery["feed_sha256"] != Value::String(feed_sha.clone())
        {
            return Err("recovery answer or feed disagrees with a direct scan".into());
        }
        if target_record.root_sha256 != target_root.root_sha256()
            || answer.count() != Some(target_root.root.count)
        {
            return Err("recovered frame record disagrees with its bytes".into());
        }
    } else {
        let packets = evidence::frame_files(&case_dir.join(C), "target", Some(&mut meter))?;
        complete_target = packets
            .iter()
            .filter(|packet| packet.len() == model::WIDTH)
            .count()
            == model::K;
        target_root_sha256 = None;
        answer = Answer::unknown(&protected.reason);
        if complete_target {
            for packet in &packets {
                packet_counts.push(model::offsets(packet).len() as u32);
            }
            let found = model::offsets(&model::concat(&packets).ok_or("incomplete")?);
            seam_only = if shape == Shape::Seam {
                packet_counts.iter().all(|count| *count == 0)
                    && found.len() == model::K - 1
                    && found.iter().all(|offset| {
                        let boundary = (*offset as usize) + 2;
                        boundary.is_multiple_of(model::WIDTH)
                            && (model::WIDTH..model::BODY_BYTES).contains(&boundary)
                    })
            } else {
                true
            };
            empty_complete = shape != Shape::Empty || found.is_empty();
        } else {
            seam_only = true;
            empty_complete = true;
        }
        if entries != 1 || case_dir.join(C).join("target/accept2.json").exists() {
            return Err("unknown recovery admitted a target".into());
        }
        if recovery["answer"] != serde_json::to_value(&answer)? {
            return Err("unknown recovery changed its reason".into());
        }
    }
    let previous_ack_preserved = protected.feed[0].root_sha256 == prior_record.root_sha256
        && protected.feed[0].activation_sha256 == case.prior.activation.sha256();
    let result = Scan {
        verdict: recovery["verdict"].as_str().unwrap_or_default().to_string(),
        answer: answer.clone(),
        answer_sha256: sha256_hex(&serde_json::to_vec(&answer)?),
        feed_entries: entries,
        feed_sha256: feed_sha,
        target_root_sha256,
        prior_root_sha256: prior_record.root_sha256,
        complete_target,
        accepted_target: decided,
        previous_ack_preserved,
        matches_recovery: serde_json::to_value(&answer)? == recovery["answer"]
            && decided == protected.possibly_chosen,
        matches_generator: answer == *expected,
        seam_only,
        empty_complete,
        packet_counts,
        ledger: meter.ledger,
    };
    ledger.merge(&result.ledger);
    Ok(result)
}
