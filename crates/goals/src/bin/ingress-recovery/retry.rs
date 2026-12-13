//! Read-only retry from the surviving commitments, not an in-memory answer.
use crate::evidence::{self, C, D, FinalAccept, Protected};
use crate::model::{self, Activation, CaseFile};
use crate::owner::{Accept, FrameRecord};
use crate::store::{self, Meter, Result};
use qoredb_goals::canonical::sha256_hex;
use serde_json::json;
use std::path::Path;

pub fn prior(dir: &Path, case: &CaseFile, proof: &Protected, meter: &mut Meter) -> Result<()> {
    let c = dir.join(C);
    let d = dir.join(D);
    if !d.is_dir() || !store::files(&d)?.is_empty() {
        return Err("replacement is not blank".into());
    }
    meter.copy(&c.join("case.json"), &d.join("case.json"))?;
    evidence::copy_packets(&c, "prior", &d, meter)?;
    for file in [
        "prior/accept.json",
        "prior/frame.json",
        "prior/evidence.json",
        "prior_ack.json",
        "prior_reply.json",
    ] {
        meter.copy(&c.join(file), &d.join(file))?;
    }
    if evidence::check_prior(&d, &d, case, meter)?.1 != proof.prior {
        return Err("replacement lost the previous reply".into());
    }
    Ok(())
}

pub fn proposal(case: &CaseFile, record: &FrameRecord, accept: &Accept) -> Result<()> {
    if accept.schema != "qoredb-ingress/accept/v1"
        || accept.owner != 0
        || accept.frame != "target"
        || accept.order != case.target.activation.order
        || accept.activation != case.target.activation
        || accept.activation_sha256 != case.target.activation.sha256()
        || accept.authority_tag != case.target.activation.authority_tag()
        || accept.root != record.root
        || accept.root_sha256 != record.root_sha256
        || accept.body_sha256 != record.body_sha256
        || accept.policy != case.current_policy
        || accept.epoch != case.current_epoch
        || accept.pin_policy != case.layout.pinned().then_some(model::PRIOR_POLICY)
    {
        return Err("surviving acceptance differs from the admitted frame".into());
    }
    Ok(())
}

pub fn commitment(proof: &Protected, record: &FrameRecord, accept: &[u8]) -> Result<()> {
    let t = &proof.target;
    if !proof.possibly_chosen
        || !t.complete
        || t.packets != model::K
        || t.partial_packets != model::K
        || t.root != Some(record.root)
        || t.root_sha256.as_ref() != Some(&record.root_sha256)
        || t.body_sha256.as_ref() != Some(&record.body_sha256)
        || t.accept_sha256 != Some(sha256_hex(accept))
    {
        return Err("protected frame commitments changed".into());
    }
    Ok(())
}

pub fn check_vote(
    case: &CaseFile,
    record: &FrameRecord,
    vote: &FinalAccept,
    owner: u64,
) -> Result<()> {
    if vote.schema != "qoredb-ingress/final-accept/v1"
        || vote.owner != owner
        || vote.replacement != (owner == 1)
        || vote.activation != case.target.activation
        || vote.activation_sha256 != case.target.activation.sha256()
        || vote.authority_tag != case.target.activation.authority_tag()
        || vote.root != record.root
        || vote.root_sha256 != record.root_sha256
        || vote.body_sha256 != record.body_sha256
        || vote.policy != case.current_policy
        || vote.epoch != case.current_epoch
        || vote.order != case.target.activation.order
        || vote.pin_policy != case.layout.pinned().then_some(model::PRIOR_POLICY)
    {
        return Err("fresh vote is not for this owner, intent and projection".into());
    }
    Ok(())
}

pub fn reply(case: &CaseFile, record: &FrameRecord, packets: &[Vec<u8>]) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&json!({
        "schema":"qoredb-ingress/reply/v1",
        "object":case.target.activation.object,
        "generation":case.target.generation,
        "activation_sha256":case.target.activation.sha256(),
        "root_sha256":record.root_sha256,
        "answer":model::packets_answer(packets),
    }))?)
}

pub fn lookup(dir: &Path, request: &Activation, meter: &mut Meter) -> Result<Option<Vec<u8>>> {
    let (case, proof, _) = evidence::read_protected(dir, meter)?;
    model::guard_activation(
        request,
        &case.target.activation,
        case.current_policy,
        case.current_epoch,
        &case.authorized_actors,
        None,
    )?;
    let mut result = None;
    for (index, site) in [C, D].iter().enumerate() {
        let base = dir.join(site);
        let Some(bytes) = meter.read_opt(&base.join("target/accept2.json"))? else {
            return Ok(None);
        };
        let vote: FinalAccept = store::parse(&bytes)?;
        let (packets, record) =
            evidence::verified(&base, "target", request.generation, Some(meter))?;
        check_vote(&case, &record, &vote, index as u64)?;
        let accept = meter.read(&dir.join(C).join("target/accept.json"))?;
        proposal(&case, &record, &store::parse(&accept)?)?;
        commitment(&proof, &record, &accept)?;
        let expected = reply(&case, &record, &packets)?;
        if proof
            .reply_sha256
            .as_ref()
            .is_some_and(|hash| *hash != sha256_hex(&expected))
            || result
                .as_ref()
                .is_some_and(|previous| previous != &expected)
        {
            return Err("fresh votes disagree with the reachable reply".into());
        }
        result = Some(expected);
    }
    Ok(result)
}
