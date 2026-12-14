//! Takeover from protected evidence plus a fresh replacement.

use crate::model::{self, Layout};
use crate::publish::PRIOR_INTENT_SHA;
use crate::record::{self, Intent, Protected, Receipt, ReceiptSpec, Refence, Reply, Withdrawal};
use crate::recover::{C, D, retry};
use crate::serve::{self, Site};
use crate::store::{self, Meter, Result};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::splice::{Index, verify};
use serde_json::json;
use std::path::Path;

pub(crate) fn taken_over(dir: &Path) -> Result<()> {
    let mut meter = Meter::new(None)?;
    for name in ["vA", "vB", "issuer", "case.json"] {
        if dir.join(name).exists() {
            return Err(format!("recovery still sees the retired {name}").into());
        }
    }
    let c = dir.join(C);
    let d = dir.join(D);
    if !c.is_dir() || dir.join("protected.json").exists() {
        return Err("protected evidence is not isolated in C".into());
    }
    if d.exists() && !store::files(&d)?.is_empty() {
        return Err("replacement is not blank".into());
    }
    let case: model::CaseFile = store::parse(&meter.read(&c.join("case.json"))?)?;
    model::check_case(
        &case,
        &sha256_hex(crate::PLAN),
        &sha256_hex(crate::PROTOCOL),
    )?;
    let intent: Intent = store::parse(&meter.read(&c.join("target/intent.json"))?)?;
    intent.check(&case.target.request)?;
    let protected: Protected = store::parse(&meter.read(&c.join("protected.json"))?)?;
    if protected.schema != "qoredb-splice/protected/v1"
        || protected.layout != case.layout.name()
        || protected.page != case.page
        || protected.authorized
        || protected.prior.request != case.prior.request
        || protected.prior.request_sha256 != case.prior.request.sha256()
        || protected.target.request != case.target.request
        || protected.target.request_sha256 != case.target.request.sha256()
        || protected.target.intent_sha256 != intent.edits_sha256
        || protected.possibly_chosen != (protected.verdict == "PossiblyChosen")
        || !matches!(protected.verdict.as_str(), "Unknown" | "PossiblyChosen")
        || protected.target.votes != u64::from(protected.possibly_chosen)
        || c.join("target/accept1.json").exists() != protected.possibly_chosen
        || protected.target.reply_uncertain && !protected.possibly_chosen
        || meter
            .read_opt(&c.join("target/reply.json"))?
            .as_ref()
            .map(|r| sha256_hex(r))
            != protected.target.reply_sha256
        || protected.target.reply_uncertain != protected.target.reply_sha256.is_some()
        || protected.feed.len() != 1
        || protected.feed[0].request_sha256 != case.prior.request.sha256()
    {
        return Err("protected evidence changed".into());
    }

    let base = meter.read(&c.join("prior/base.bin"))?;
    if base.len() != case.base_len as usize || sha256_hex(&base) != protected.prior.body_sha256 {
        return Err("protected prior base changed".into());
    }
    let index = Index::build(&base, case.page).map_err(|error| format!("index: {error}"))?;
    let prior_seal = index.seal();
    if prior_seal != protected.prior.seal
        || serve::sha256_of(&prior_seal) != protected.prior.seal_sha256
        || prior_seal.len != case.base_len
        || prior_seal.count != serve::count_aba(&base)
    {
        return Err("protected prior seal no longer derives from its bytes".into());
    }
    let prior_receipt: Receipt = store::parse(&meter.read(&c.join("prior/receipt.json"))?)?;
    let want = ReceiptSpec {
        site: 0,
        frame: "prior",
        request: &case.prior.request,
        intent_sha256: PRIOR_INTENT_SHA,
        seal: prior_seal,
        seal_sha256: &protected.prior.seal_sha256,
        body_sha256: &protected.prior.body_sha256,
        policy: model::POLICY_PRIOR,
        epoch: model::EPOCH_PRIOR,
        order: model::ORDER_PRIOR,
        replacement: false,
    };
    prior_receipt.check(&want)?;
    let confirmed: Receipt = store::parse(&meter.read(&c.join("prior/accept.json"))?)?;
    confirmed.check(&want)?;
    let saved: qoredb_goals::splice::Seal = store::parse(&meter.read(&c.join("prior/seal.json"))?)?;
    if saved != prior_seal {
        return Err("protected prior seal changed".into());
    }
    if sha256_hex(&meter.read(&c.join("prior/receipt.json"))?) != protected.prior.receipt_sha256 {
        return Err("prior receipt hash changed".into());
    }
    model::check_feed(
        &protected.feed,
        &case.prior.request,
        &protected.prior.seal_sha256,
        None,
    )?;

    crate::guard::replace_prior(&c, &d, &case, &protected, &mut meter)?;
    crate::guard::role(&c, &case, &protected, &mut meter)?;
    meter.ledger.replay_positions = 3;
    if protected.verdict == "Unknown" {
        if protected.possibly_chosen || protected.target.votes != 0 {
            return Err("an unknown verdict carries a vote".into());
        }
        if c.join("target/accept_fresh.json").exists() {
            return Err("an unknown verdict grew a fresh vote".into());
        }
        let answer = serve::Answer::unknown(&protected.reason);
        let report = json!({
            "schema":"qoredb-splice/recovery2/v1",
            "verdict":"Unknown","reason":protected.reason,
            "answer":answer,"answer_sha256":serve::sha256_of(&answer),
            "feed":protected.feed,"feed_sha256":model::feed_sha256(&protected.feed),
            "reply_sha256":serde_json::Value::Null,
            "replay_positions":meter.ledger.replay_positions,"replay_cap":model::REPLAY_CAP,
            "log_operations":0,"retry_stable":false,"changed_retry_denied":null,
            "withdrawal_denied":serde_json::Value::Null,
            "stale_backup_denied":serde_json::Value::Null,
            "current_fence_accepted":false,
            "single_survivor_authorized":false,
            "no_invented_publication":true,
            "sources":{
                "c":true,"replacement":true,"owner_a":false,"owner_b":false,
                "issuer":false,"retired":0,"generator":0,"expected":0
            },
            "ledger":meter.ledger,
        });
        store::put(&dir.join("recovery2.json"), &serde_json::to_vec(&report)?)?;
        return Ok(());
    }

    let site = Site {
        base: &c.join("prior/base.bin"),
        descriptor: &c.join("target/descriptor.json"),
        image: &c.join("target/image.bin"),
    };
    let served = serve::serve(case.layout, case.base_len, &intent.edits, site, &mut meter)?;
    if served.bytes.len() != protected.target.content_len as usize
        || sha256_hex(&served.bytes) != protected.target.body_sha256
        || served.answer != protected.target.answer
        || serve::sha256_of(&served.answer) != protected.target.answer_sha256
        || served.replay > model::REPLAY_CAP
    {
        return Err("protected representation does not reproduce its record".into());
    }
    let proof: Vec<qoredb_goals::splice::Item> =
        store::parse(&meter.read(&c.join("target/proof.json"))?)?;
    let seal = verify(
        case.base_len,
        Some(prior_seal),
        case.page,
        &intent.edits,
        &proof,
    )
    .map_err(|error| format!("protected proof: {error}"))?;
    if seal != protected.target.seal
        || seal.len as usize != served.bytes.len()
        || seal.count != served.answer.count
    {
        return Err("protected proof or seal disagrees with the served content".into());
    }

    let a_vote: Receipt = store::parse(&meter.read(&c.join("target/accept1.json"))?)?;
    let vote_want = |site: u64, replacement: bool| ReceiptSpec {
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
    a_vote.check(&vote_want(0, false))?;
    model::authorize(&case.target.request, &case.target.request, &case.current)?;

    let backup: Receipt = store::parse(&meter.read(&c.join("target/stale_backup.json"))?)?;
    if backup != prior_receipt {
        return Err("stale backup is not the acknowledged prior receipt".into());
    }
    let stale_denied = model::authorize(&backup.request, &case.target.request, &case.current)
        .err()
        .ok_or("stale backup authorized")?;
    if stale_denied != "stale_grant" {
        return Err(format!("stale backup failed for another reason: {stale_denied}").into());
    }

    replacement(&c, &d, &case, &protected, &mut meter)?;
    crate::guard::role(&d, &case, &protected, &mut meter)?;
    let fresh = |site: u64, replacement: bool| {
        record::receipt(record::ReceiptSpec {
            site,
            frame: "fresh",
            request: &case.target.request,
            intent_sha256: &intent.edits_sha256,
            seal,
            seal_sha256: &protected.target.seal_sha256,
            body_sha256: &protected.target.body_sha256,
            policy: model::POLICY_CURRENT,
            epoch: model::EPOCH_CURRENT,
            order: model::ORDER_TARGET,
            replacement,
        })
    };
    meter.put(
        &c.join("target/accept_fresh.json"),
        &serde_json::to_vec(&fresh(0, false))?,
    )?;
    if retry(dir, &case.current, &mut meter)?.is_some() {
        return Err("a single fresh acceptance released a reply".into());
    }
    meter.put(
        &d.join("target/accept_fresh.json"),
        &serde_json::to_vec(&fresh(1, true))?,
    )?;
    let reply_bytes =
        retry(dir, &case.current, &mut meter)?.ok_or("a fresh pair did not authorize")?;
    if retry(dir, &case.current, &mut meter)?.as_ref() != Some(&reply_bytes) {
        return Err("retry returned a different result".into());
    }
    if protected
        .target
        .reply_sha256
        .as_ref()
        .is_some_and(|hash| *hash != sha256_hex(&reply_bytes))
    {
        return Err("the reachable reply changed before release".into());
    }
    meter.put(&c.join("target/reply.json"), &reply_bytes)?;
    meter.put(&d.join("target/reply.json"), &reply_bytes)?;
    if retry(dir, &case.current, &mut meter)?.as_ref() != Some(&reply_bytes) {
        return Err("stored reply was not stable".into());
    }
    let snapshot = crate::guard::snapshot(dir, &case, &reply_bytes)?;

    let prior_entry = model::FeedEntry::of(
        1,
        &case.prior.request,
        model::PRIOR_VERSION,
        &protected.prior.seal_sha256,
    );
    let target_entry = model::FeedEntry::of(
        2,
        &case.target.request,
        model::TARGET_VERSION,
        &protected.target.seal_sha256,
    );
    let entries = model::feed(&prior_entry, Some(&target_entry));
    model::check_feed(
        &entries,
        &case.prior.request,
        &protected.prior.seal_sha256,
        Some(&(
            case.target.request.clone(),
            protected.target.seal_sha256.clone(),
        )),
    )?;
    let feed_sha256 = model::feed_sha256(&entries);
    let reply_value: Reply = store::parse(&reply_bytes)?;
    if reply_value.feed_sha256 != feed_sha256
        || reply_value.request_sha256 != case.target.request.sha256()
        || reply_value.seal != seal
    {
        return Err("released reply does not bind the resolved feed".into());
    }

    let withdrawn = model::withdrawn();
    let withdrawal_denied =
        model::authorize(&case.target.request, &case.target.request, &withdrawn)
            .err()
            .ok_or("withdrawn grant authorized")?;
    if withdrawal_denied != "retired_grant" || retry(dir, &withdrawn, &mut meter).is_ok() {
        return Err("withdrawal did not fail closed".into());
    }
    let mut changed = case.target.request.clone();
    changed.retry = sha256_hex(b"qoredb-splice/retry/v1\0changed");
    let changed_denied = model::authorize(&changed, &case.target.request, &case.current)
        .err()
        .ok_or("changed retry authorized")?;
    if changed_denied != "changed_retry" {
        return Err("a changed retry failed for another reason".into());
    }
    let withdrawal = Withdrawal {
        schema: "qoredb-splice/withdrawal/v1".into(),
        grant: case.current.grant,
        owner: case.target.request.terms.owner,
        tenant: case.target.request.terms.tenant,
        policy: withdrawn.policy,
        epoch: withdrawn.epoch,
        order: withdrawn.order,
        retired: withdrawn.retired,
        denied: withdrawal_denied.clone(),
    };
    meter.put(
        &c.join("target/withdrawal.json"),
        &serde_json::to_vec(&withdrawal)?,
    )?;
    let refence = Refence {
        schema: "qoredb-splice/refence/v1".into(),
        stale_request_sha256: backup.request.sha256(),
        stale_denied: stale_denied.clone(),
        current_request_sha256: case.target.request.sha256(),
        current_accepted: true,
    };
    meter.put(
        &c.join("target/refence.json"),
        &serde_json::to_vec(&refence)?,
    )?;

    let report = json!({
        "schema":"qoredb-splice/recovery2/v1",
        "verdict":"Decided",
        "reason":protected.reason,
        "answer":served.answer,
        "answer_sha256":protected.target.answer_sha256,
        "feed":entries,
        "feed_sha256":feed_sha256,
        "reply_sha256":sha256_hex(&reply_bytes),
        "replay_positions":meter.ledger.replay_positions,
        "log_operations":served.replay,
        "snapshot":snapshot,
        "replay_cap":model::REPLAY_CAP,
        "edits":intent.edits.len(),
        "opened_bytes":served.opened_bytes,
        "retry_stable":true,
        "changed_retry_denied":true,
        "withdrawal_denied":withdrawal_denied,
        "stale_backup_denied":stale_denied,
        "current_fence_accepted":true,
        "single_survivor_authorized":false,
        "no_invented_publication":false,
        "sources":{
            "c":true,"replacement":true,"owner_a":false,"owner_b":false,
            "issuer":false,"retired":0,"generator":0,"expected":0
        },
        "ledger":meter.ledger,
    });
    store::put(&dir.join("recovery2.json"), &serde_json::to_vec(&report)?)?;
    Ok(())
}

fn replacement(
    c: &Path,
    d: &Path,
    case: &model::CaseFile,
    protected: &Protected,
    meter: &mut Meter,
) -> Result<()> {
    store::ensure_dir(d)?;
    meter.copy(&c.join("target/intent.json"), &d.join("target/intent.json"))?;
    meter.copy(&c.join("target/proof.json"), &d.join("target/proof.json"))?;
    meter.copy(&c.join("target/seal.json"), &d.join("target/seal.json"))?;
    meter.copy(&c.join("target/record.json"), &d.join("target/record.json"))?;
    if case.layout == Layout::Tree {
        meter.copy(
            &c.join("target/descriptor.json"),
            &d.join("target/descriptor.json"),
        )?;
    }
    if case.layout == Layout::Image {
        meter.copy(&c.join("target/image.bin"), &d.join("target/image.bin"))?;
    }
    let reproduced = match case.layout {
        Layout::Log => {
            sha256_hex(&meter.read(&d.join("prior/base.bin"))?)
                == sha256_hex(&meter.read(&c.join("prior/base.bin"))?)
                && meter.read(&d.join("target/intent.json"))?
                    == meter.read(&c.join("target/intent.json"))?
        }
        Layout::Tree => {
            sha256_hex(&meter.read(&d.join("target/descriptor.json"))?)
                == sha256_hex(&meter.read(&c.join("target/descriptor.json"))?)
                && sha256_hex(&meter.read(&d.join("prior/base.bin"))?)
                    == sha256_hex(&meter.read(&c.join("prior/base.bin"))?)
        }
        Layout::Image => {
            sha256_hex(&meter.read(&d.join("target/image.bin"))?) == protected.target.body_sha256
        }
    };
    if !reproduced {
        return Err("replacement does not reproduce the protected representation".into());
    }
    meter.mark("replacement", 1)?;
    Ok(())
}
