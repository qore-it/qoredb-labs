//! Durable protection records shared by recovery, verification and controls.

use crate::model::{self, Activation, CaseFile, FeedEntry};
use crate::owner::{self, FrameRecord, Pin};
use crate::store::{self, Meter, Result};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::ingress::Summary;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

pub const C: &str = "C";
pub const D: &str = "vD";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PriorEvidence {
    pub activation: Activation,
    pub root: Summary,
    pub root_sha256: String,
    pub body_sha256: String,
    pub accept_sha256: String,
    pub reply_sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct TargetEvidence {
    pub complete: bool,
    pub accepted: bool,
    pub packets: usize,
    pub partial_packets: usize,
    pub root: Option<Summary>,
    pub root_sha256: Option<String>,
    pub body_sha256: Option<String>,
    pub accept_sha256: Option<String>,
    pub reply_sha256: Option<String>,
    pub reply_uncertain: bool,
    pub pin_policy: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Protected {
    pub schema: String,
    pub layout: String,
    pub verdict: String,
    pub reason: String,
    pub possibly_chosen: bool,
    pub authorized: bool,
    pub prior: PriorEvidence,
    pub target: TargetEvidence,
    pub feed: Vec<FeedEntry>,
    pub reply_sha256: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FinalAccept {
    pub schema: String,
    pub owner: u64,
    pub replacement: bool,
    pub activation: Activation,
    pub activation_sha256: String,
    pub authority_tag: String,
    pub root: Summary,
    pub root_sha256: String,
    pub body_sha256: String,
    pub policy: u64,
    pub epoch: u64,
    pub order: u64,
    pub pin_policy: Option<u64>,
}

pub fn check_pin(pin: &Pin, record: &FrameRecord) -> Result<()> {
    if pin.schema != "qoredb-ingress/pin/v1"
        || pin.generation != record.generation
        || pin.policy != model::PRIOR_POLICY
        || pin.root != record.root
        || pin.root_sha256 != record.root_sha256
        || pin.index_sha256 != record.projection_sha256
    {
        return Err("stale pin or wrong projection coverage".into());
    }
    Ok(())
}

pub fn prior_entry(prior: &PriorEvidence) -> FeedEntry {
    FeedEntry {
        seq: 1,
        object: prior.activation.object,
        generation: prior.activation.generation,
        root_sha256: prior.root_sha256.clone(),
        activation_sha256: prior.activation.sha256(),
        policy: prior.activation.policy,
        epoch: prior.activation.epoch,
    }
}

pub fn frame_files(dir: &Path, frame: &str, meter: Option<&mut Meter>) -> Result<Vec<Vec<u8>>> {
    owner::read_packets(dir, frame, meter)
}

pub fn verified(
    dir: &Path,
    frame: &str,
    generation: u64,
    mut meter: Option<&mut Meter>,
) -> Result<(Vec<Vec<u8>>, FrameRecord)> {
    let packets = frame_files(dir, frame, meter.as_deref_mut())?;
    let rooted = model::root_packets(generation, &packets)?;
    let path = dir.join(frame).join("frame.json");
    let record: FrameRecord = store::parse(&match meter {
        Some(m) => m.read(&path)?,
        None => store::read(&path)?,
    })?;
    if record.schema != "qoredb-ingress/frame/v1"
        || record.scope != model::scope(generation)
        || !record.complete
        || !record.independently_validated
        || record.packets != model::K
        || record.generation != generation
        || record.root != rooted.root
        || record.root_sha256 != owner::root_sha256(&rooted.root)
        || record.body_sha256 != sha256_hex(&model::concat(&packets).ok_or("incomplete packets")?)
        || record.projection_sha256 != owner::projection_sha256(&rooted.leaf_roots)?
        || model::packets_answer(&packets).count() != Some(rooted.root.count)
    {
        return Err(format!("{frame} evidence disagrees with its bytes").into());
    }
    Ok((packets, record))
}

/// Verify the previous acknowledged transaction from an owner plus issuer records.
pub fn check_prior(
    owner_dir: &Path,
    issuer_dir: &Path,
    case: &CaseFile,
    meter: &mut Meter,
) -> Result<(Vec<Vec<u8>>, PriorEvidence)> {
    let (packets, record) = verified(owner_dir, "prior", case.prior.generation, Some(meter))?;
    let accept_bytes = meter.read(&owner_dir.join("prior/accept.json"))?;
    let accept: owner::Accept = store::parse(&accept_bytes)?;
    let tag = case.prior.activation.authority_tag();
    if accept.owner != 0
        || accept.frame != "prior"
        || accept.order != case.prior.activation.order
        || accept.pin_policy.is_some()
        || accept.activation != case.prior.activation
        || accept.activation_sha256 != case.prior.activation.sha256()
        || accept.authority_tag != tag
        || accept.root != record.root
        || accept.root_sha256 != record.root_sha256
        || accept.body_sha256 != record.body_sha256
        || accept.policy != model::PRIOR_POLICY
        || accept.epoch != model::PRIOR_EPOCH
    {
        return Err("prior acceptance does not bind the acknowledged frame".into());
    }
    let ack_bytes = meter.read(&issuer_dir.join("prior_ack.json"))?;
    let ack: Value = serde_json::from_slice(&ack_bytes)?;
    if ack["activation_sha256"] != json!(case.prior.activation.sha256())
        || ack["root_sha256"] != json!(record.root_sha256)
        || ack["body_sha256"] != json!(record.body_sha256)
    {
        return Err("issuer acknowledgement disagrees with the prior frame".into());
    }
    let reply_bytes = meter.read(&issuer_dir.join("prior_reply.json"))?;
    let reply: Value = serde_json::from_slice(&reply_bytes)?;
    if ack["reply_sha256"] != sha256_hex(&reply_bytes)
        || reply["object"] != case.prior.activation.object
        || reply["generation"] != case.prior.generation
        || reply["activation_sha256"] != json!(case.prior.activation.sha256())
        || reply["root_sha256"] != json!(record.root_sha256)
        || reply["answer"] != serde_json::to_value(model::packets_answer(&packets))?
    {
        return Err("prior reply is not reachable from the acknowledged evidence".into());
    }
    Ok((
        packets,
        PriorEvidence {
            activation: case.prior.activation.clone(),
            root: record.root,
            root_sha256: record.root_sha256,
            body_sha256: record.body_sha256,
            accept_sha256: sha256_hex(&accept_bytes),
            reply_sha256: sha256_hex(&reply_bytes),
        },
    ))
}

pub fn copy_packets(
    src: &Path,
    frame: &str,
    dst: &Path,
    meter: &mut Meter,
) -> Result<(usize, usize)> {
    let want = dst.join(frame).join("packets");
    store::ensure_dir(&want)?;
    let packets = owner::read_packets(src, frame, Some(meter))?;
    let mut total = 0;
    for (stripe, packet) in packets.iter().enumerate() {
        meter.put(&want.join(format!("{stripe:02}.bin")), packet)?;
        meter.ledger.copies += 1;
        total += 1;
    }
    Ok((
        total,
        packets
            .iter()
            .filter(|packet| packet.len() == model::WIDTH)
            .count(),
    ))
}

pub fn check_proposal(
    dir: &Path,
    case: &CaseFile,
    a_root: &str,
    meter: Option<&mut Meter>,
) -> Result<Value> {
    let bytes = match meter {
        Some(meter) => meter.read(&dir.join("issuer/target_proposal.json"))?,
        None => store::read(&dir.join("issuer/target_proposal.json"))?,
    };
    let proposal: Value = serde_json::from_slice(&bytes)?;
    let root: Summary = serde_json::from_value(proposal["issuer_root"].clone())?;
    if proposal["layout"] != case.layout.name()
        || owner::root_sha256(&root) != a_root
        || proposal["scope"] != json!(model::scope(case.target.generation))
        || proposal["activation"] != serde_json::to_value(&case.target.activation)?
        || proposal["issuer_root_sha256"] != json!(a_root)
    {
        return Err("proposal does not match the surviving projection".into());
    }
    match case.layout {
        model::Layout::Joined => {
            if proposal["owner_a_compact"] != json!(a_root)
                || proposal["owner_b_compact"] != json!(a_root)
            {
                return Err("joined compact roots disagree".into());
            }
        }
        model::Layout::Local => {
            if !proposal["owner_a_compact"].is_null() || !proposal["owner_b_compact"].is_null() {
                return Err("local gate relies on returned roots".into());
            }
        }
        model::Layout::Resident => {
            if proposal["pin_policy"] != model::PRIOR_POLICY
                || proposal["pin_root_sha256"] != json!(a_root)
            {
                return Err("resident pin root disagrees".into());
            }
        }
    }
    Ok(proposal)
}

pub fn uncertain_reply(
    dir: &Path,
    case: &CaseFile,
    record: &FrameRecord,
    packets: &[Vec<u8>],
    meter: Option<&mut Meter>,
) -> Result<Option<Vec<u8>>> {
    let path = dir.join("issuer/target_reply.json");
    let bytes = match meter {
        Some(meter) => meter.read_opt(&path)?,
        None => store::read_opt(&path)?,
    };
    let Some(bytes) = bytes else {
        return Ok(None);
    };
    let reply: Value = serde_json::from_slice(&bytes)?;
    if reply["activation_sha256"] != json!(case.target.activation.sha256())
        || reply["root_sha256"] != json!(record.root_sha256)
        || reply["answer"] != serde_json::to_value(model::packets_answer(packets))?
    {
        return Err("uncertain reply does not follow from the surviving evidence".into());
    }
    Ok(Some(bytes))
}

pub fn read_protected(
    dir: &Path,
    meter: &mut Meter,
) -> Result<(CaseFile, Protected, PriorEvidence)> {
    let case: CaseFile = serde_json::from_slice(&meter.read(&dir.join(C).join("case.json"))?)?;
    model::validate_case(&case)?;
    let protected: Protected =
        serde_json::from_slice(&meter.read(&dir.join(C).join("protected.json"))?)?;
    let c = dir.join(C);
    let (_, prior) = check_prior(&c, &c, &case, meter)?;
    let evidence: PriorEvidence =
        serde_json::from_slice(&meter.read(&dir.join(C).join("prior/evidence.json"))?)?;
    if evidence != protected.prior
        || evidence != prior
        || protected.authorized
        || protected.layout != case.layout.name()
        || protected.feed != [prior_entry(&prior)]
        || protected.target.accepted != protected.possibly_chosen
        || protected.target.accepted != c.join("target/accept.json").exists()
        || protected.verdict
            != if protected.possibly_chosen {
                "PossiblyChosen"
            } else {
                "Unknown"
            }
        || protected.target.reply_uncertain != protected.reply_sha256.is_some()
        || protected.reply_sha256 != protected.target.reply_sha256
        || protected.target.reply_uncertain && !protected.possibly_chosen
    {
        return Err("protected prior evidence changed".into());
    }
    Ok((case, protected, evidence))
}

pub fn write_record(
    dst: &Path,
    frame: &str,
    record: &FrameRecord,
    meter: &mut Meter,
) -> Result<()> {
    store::ensure_dir(&dst.join(frame))?;
    meter.put(
        &dst.join(frame).join("frame.json"),
        &serde_json::to_vec(record)?,
    )?;
    Ok(())
}

pub fn read_pin(dir: &Path, meter: &mut Meter) -> Result<Pin> {
    Ok(serde_json::from_slice(
        &meter.read(&dir.join("target/pin.json"))?,
    )?)
}

pub fn final_accept(
    dir: &Path,
    owner: (u64, bool),
    case: &CaseFile,
    root: &Summary,
    body_sha256: &str,
    pin_policy: Option<u64>,
    meter: &mut Meter,
) -> Result<FinalAccept> {
    let (owner_id, replacement) = owner;
    let accept = FinalAccept {
        schema: "qoredb-ingress/final-accept/v1".into(),
        owner: owner_id,
        replacement,
        activation: case.target.activation.clone(),
        activation_sha256: case.target.activation.sha256(),
        authority_tag: case.target.activation.authority_tag(),
        root: *root,
        root_sha256: owner::root_sha256(root),
        body_sha256: body_sha256.to_string(),
        policy: case.current_policy,
        epoch: case.current_epoch,
        order: case.target.activation.order,
        pin_policy,
    };
    let base = if replacement {
        dir.join(D)
    } else {
        dir.join(C)
    };
    meter.put(
        &base.join("target/accept2.json"),
        &serde_json::to_vec(&accept)?,
    )?;
    Ok(accept)
}
