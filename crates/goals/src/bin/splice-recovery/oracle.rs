//! Independent audit: direct scans against the editing reference and both
//! other authorities, using only the surviving physical files.

use crate::model::{self, Layout};
use crate::record::{Intent, Protected, Receipt, ReceiptSpec};
use crate::recover::C;
use crate::serve::{self, Answer};
use crate::store::{self, Ledger, Meter, Result};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::splice::{Seal, verify};
use serde_json::Value;
use std::path::Path;

pub struct Scan {
    pub answer: Answer,
    pub answer_sha256: String,
    pub reference_sha256: String,
    pub tree_sha256: String,
    pub image_sha256: String,
    pub seal_sha256: String,
    pub prior_seal_sha256: String,
    pub feed_entries: usize,
    pub ledger: Ledger,
}

pub fn scan(case_dir: &Path, ledger: &mut Ledger) -> Result<Scan> {
    let mut meter = Meter::new(None)?;
    let c = case_dir.join(C);
    let case: model::CaseFile = store::parse(&meter.read(&c.join("case.json"))?)?;
    let intent: Intent = store::parse(&meter.read(&c.join("target/intent.json"))?)?;
    let protected: Protected = store::parse(&meter.read(&c.join("protected.json"))?)?;
    let recovery: Value = serde_json::from_slice(&meter.read(&case_dir.join("recovery2.json"))?)?;
    let decided = recovery["verdict"] == "Decided";
    if intent.request != case.target.request {
        return Err("durable intent differs from the case request".into());
    }
    let base = meter.read(&c.join("prior/base.bin"))?;
    let (reference, rebuilt) =
        qoredb_goals::splice::oracle::reference(&base, case.page, &intent.edits)?;
    let reference_sha256 = sha256_hex(&reference);
    let derived = serve::descriptor(&base, case.page, &intent.edits)?;
    let (tree, _opened) = serve::serve_descriptor(&derived, &c.join("prior/base.bin"), &mut meter)?;
    let image = if case.layout == Layout::Image {
        meter.read(&c.join("target/image.bin"))?
    } else {
        reference.clone()
    };
    let tree_sha256 = sha256_hex(&tree);
    let image_sha256 = sha256_hex(&image);
    if case.layout == Layout::Tree {
        let persisted = meter.read(&c.join("target/descriptor.json"))?;
        if persisted != serde_json::to_vec(&derived)? {
            return Err("the persisted tree descriptor differs from the direct ranges".into());
        }
    }
    if reference_sha256 != protected.target.body_sha256
        || tree_sha256 != reference_sha256
        || image_sha256 != reference_sha256
        || reference.len() != case.base_len as usize
    {
        return Err("the three authorities disagree with the editing reference".into());
    }
    let answer = Answer::of(&reference)?;
    if serve::sha256_of(&answer) != protected.target.answer_sha256 {
        return Err("the accepted posting differs from the direct scan".into());
    }
    let proof: Vec<qoredb_goals::splice::Item> =
        store::parse(&meter.read(&c.join("target/proof.json"))?)?;
    let prior_seal: Seal = store::parse(&meter.read(&c.join("prior/seal.json"))?)?;
    let seal = verify(
        case.base_len,
        Some(prior_seal),
        case.page,
        &intent.edits,
        &proof,
    )?;
    if seal != rebuilt
        || seal != protected.target.seal
        || seal.len as usize != reference.len()
        || seal.count != answer.count
    {
        return Err("the proof does not derive the accepted seal".into());
    }
    let entries: Vec<model::FeedEntry> = serde_json::from_value(recovery["feed"].clone())?;
    let target = (entries.len() > 1).then_some((
        case.target.request.clone(),
        protected.target.seal_sha256.clone(),
    ));
    model::check_feed(
        &entries,
        &case.prior.request,
        &protected.prior.seal_sha256,
        target.as_ref(),
    )?;
    let feed_sha256 = model::feed_sha256(&entries);
    if decided {
        if recovery["answer"] != serde_json::to_value(&answer)?
            || recovery["answer_sha256"] != serde_json::Value::String(serve::sha256_of(&answer))
            || recovery["feed_sha256"] != serde_json::Value::String(feed_sha256.clone())
        {
            return Err(
                "recovery answer, joint seal or feed disagrees with the direct scan".into(),
            );
        }
        let a_vote: Receipt = store::parse(&meter.read(&c.join("target/accept1.json"))?)?;
        let want = |site: u64, replacement: bool| ReceiptSpec {
            site,
            frame: "target",
            request: &case.target.request,
            intent_sha256: &intent.edits_sha256,
            seal,
            seal_sha256: &protected.target.seal_sha256,
            body_sha256: &protected.target.body_sha256,
            policy: model::POLICY_CURRENT,
            epoch: model::EPOCH_CURRENT,
            order: model::ORDER_TARGET,
            replacement,
        };
        a_vote.check(&want(0, false))?;
        model::check_feed(
            &entries,
            &case.prior.request,
            &protected.prior.seal_sha256,
            target.as_ref(),
        )?;
        let reply_bytes = meter.read(&c.join("target/reply.json"))?;
        if crate::recover::retry(case_dir, &case.current, &mut meter)?.as_deref()
            != Some(&reply_bytes)
            || meter.read(&case_dir.join(crate::recover::D).join("target/reply.json"))?
                != reply_bytes
            || recovery["reply_sha256"] != sha256_hex(&reply_bytes)
            || recovery["retry_stable"] != true
            || recovery["changed_retry_denied"] != true
        {
            return Err("fresh replacement or retry answer changed".into());
        }
        let reply: crate::record::Reply = store::parse(&reply_bytes)?;
        if reply.request_sha256 != case.target.request.sha256()
            || reply.seal != seal
            || reply.answer_sha256 != protected.target.answer_sha256
            || reply.feed_sha256 != feed_sha256
        {
            return Err("released reply binds the wrong request, seal or feed".into());
        }
    } else if entries.len() != 1 || recovery["answer"]["kind"] != "Unknown" {
        return Err("an unresolved takeover grew a publication".into());
    }
    let prior_seal_sha256 = serve::sha256_of(&prior_seal);
    let result = Scan {
        answer,
        answer_sha256: serve::sha256_of(&Answer::of(&reference)?),
        reference_sha256,
        tree_sha256,
        image_sha256,
        seal_sha256: serve::sha256_of(&seal),
        prior_seal_sha256,
        feed_entries: entries.len(),
        ledger: meter.ledger,
    };
    ledger.merge(&result.ledger);
    Ok(result)
}
