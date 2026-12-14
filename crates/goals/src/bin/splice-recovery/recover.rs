//! Recovery: re-protect one survivor, then hand off to the takeover.

use crate::model::{self, Current, Layout};
use crate::publish::PRIOR_INTENT_SHA;
use crate::record::{
    self, Intent, PriorState, Protected, Receipt, ReceiptSpec, Reply, Representation, TargetState,
};
use crate::serve;
use crate::store::{self, Meter, Result};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::splice::{Index, verify};
use serde_json::json;
use std::io::{self, Read, Write};
use std::path::Path;

pub const C: &str = "C";
pub const D: &str = "vD";

pub fn child(dir: &Path, stage: &str) -> Result<()> {
    match stage {
        "1" => first(dir),
        "2" => crate::takeover::taken_over(dir),
        _ => Err("unknown recovery stage".into()),
    }
}

fn first(dir: &Path) -> Result<()> {
    let mut meter = Meter::new(None)?;
    let case: model::CaseFile = store::parse(&meter.read(&dir.join("case.json"))?)?;
    model::check_case(
        &case,
        &sha256_hex(crate::PLAN),
        &sha256_hex(crate::PROTOCOL),
    )?;
    if !dir.join("vA").is_dir()
        || dir.join("vB").exists()
        || dir.join("publisher.json").exists()
        || dir.join("issuer/journal.jsonl").exists()
    {
        return Err("owner set at the failure boundary is not the survivor alone".into());
    }
    let a = dir.join("vA");
    let issuer = dir.join("issuer");
    let base = meter.read(&a.join("prior/base.bin"))?;
    if base.len() != case.base_len as usize {
        return Err("prior base is incomplete".into());
    }
    let prior_body = sha256_hex(&base);
    let index = Index::build(&base, case.page).map_err(|error| format!("index: {error}"))?;
    let prior_seal = index.seal();
    let prior_seal_sha = serve::sha256_of(&prior_seal);
    if prior_seal.len != case.base_len || prior_seal.count != serve::count_aba(&base) {
        return Err("prior seal does not summarize the base".into());
    }
    let prior_receipt: Receipt = store::parse(&meter.read(&a.join("prior/receipt.json"))?)?;
    let want = ReceiptSpec {
        site: 0,
        frame: "prior",
        request: &case.prior.request,
        intent_sha256: PRIOR_INTENT_SHA,
        seal: prior_seal,
        seal_sha256: &prior_seal_sha,
        body_sha256: &prior_body,
        policy: model::POLICY_PRIOR,
        epoch: model::EPOCH_PRIOR,
        order: model::ORDER_PRIOR,
        replacement: false,
    };
    prior_receipt.check(&want)?;
    let issuer_accept: Receipt = store::parse(&meter.read(&issuer.join("prior/accept.json"))?)?;
    issuer_accept.check(&want)?;
    let vendor_seal: qoredb_goals::splice::Seal =
        store::parse(&meter.read(&issuer.join("prior/seal.json"))?)?;
    if vendor_seal != prior_seal {
        return Err("issuer prior seal differs from the owner base".into());
    }

    let intent: Intent = store::parse(&meter.read(&a.join("target/intent.json"))?)?;
    intent.check(&case.target.request)?;
    let issuer_intent = meter.read(&issuer.join("target/intent.json"))?;
    if issuer_intent != serde_json::to_vec(&intent)? {
        return Err("issuer and owner intents differ".into());
    }
    let proof: Vec<qoredb_goals::splice::Item> =
        store::parse(&meter.read(&issuer.join("target/proof.json"))?)?;
    let seal: qoredb_goals::splice::Seal =
        store::parse(&meter.read(&issuer.join("target/seal.json"))?)?;
    let derived = verify(
        case.base_len,
        Some(prior_seal),
        case.page,
        &intent.edits,
        &proof,
    )
    .map_err(|error| format!("protected proof: {error}"))?;
    if derived != seal {
        return Err("protected proof does not derive the committed seal".into());
    }
    let representation: Representation =
        store::parse(&meter.read(&issuer.join("target/record.json"))?)?;
    if crate::guard::checked(&a, &case, &mut meter)? != representation {
        return Err("survivor disagrees with issuer representation".into());
    }
    let fork_sha256 = crate::guard::fork(&a, &case, &mut meter)?;
    if representation.schema != "qoredb-splice/record/v1"
        || representation.layout != case.layout.name()
        || representation.page != case.page
        || representation.base_len != case.base_len
        || representation.base_sha256 != prior_body
        || representation.content_len != case.base_len
        || representation.replay > model::REPLAY_CAP
    {
        return Err("publication record disagrees with the case".into());
    }
    match case.layout {
        Layout::Tree => {
            let descriptor_bytes = meter.read(&issuer.join("target/descriptor.json"))?;
            if representation.descriptor_sha256.as_deref()
                != Some(sha256_hex(&descriptor_bytes).as_str())
            {
                return Err("tree descriptor changed after publication".into());
            }
        }
        Layout::Image => {
            let image = meter.read(&a.join("target/image.bin"))?;
            if representation.image_sha256.as_deref() != Some(sha256_hex(&image).as_str())
                || sha256_hex(&image) != representation.content_sha256
            {
                return Err("image bytes changed after publication".into());
            }
        }
        Layout::Log => {}
    }

    let a_vote: Option<Receipt> = match meter.read_opt(&a.join("target/accept1.json"))? {
        Some(bytes) => Some(store::parse(&bytes)?),
        None => None,
    };
    let seal_sha = serve::sha256_of(&seal);
    let vote_want = |site: u64, replacement: bool| ReceiptSpec {
        site,
        frame: "target",
        request: &case.target.request,
        intent_sha256: &intent.edits_sha256,
        seal,
        seal_sha256: &seal_sha,
        body_sha256: &representation.content_sha256,
        policy: model::POLICY_CURRENT,
        epoch: model::EPOCH_CURRENT,
        order: model::ORDER_TARGET,
        replacement,
    };
    if let Some(vote) = &a_vote {
        vote.check(&vote_want(0, false))?;
    }
    let reply_bytes = meter.read_opt(&issuer.join("target/reply.json"))?;
    if reply_bytes.is_some() && a_vote.is_none() {
        return Err("a reachable reply exists without an acceptance".into());
    }
    if let Some(bytes) = &reply_bytes {
        let value: Reply = store::parse(bytes)?;
        let prior_entry = model::FeedEntry::of(
            1,
            &case.prior.request,
            model::PRIOR_VERSION,
            &prior_seal_sha,
        );
        let target_entry = model::FeedEntry::of(
            2,
            &case.target.request,
            model::TARGET_VERSION,
            &serve::sha256_of(&seal),
        );
        if value.schema != "qoredb-splice/reply/v1"
            || value.request_sha256 != case.target.request.sha256()
            || value.seal != seal
            || value.answer != representation.answer
            || value.answer_sha256 != representation.answer_sha256
            || value.feed_sha256
                != model::feed_sha256(&model::feed(&prior_entry, Some(&target_entry)))
        {
            return Err("reachable reply does not follow from the protected evidence".into());
        }
    }
    let votes = u64::from(a_vote.is_some());
    let (verdict, reason) = if votes > 0 {
        (
            "PossiblyChosen",
            if reply_bytes.is_some() {
                "reachable_unacknowledged_reply"
            } else {
                "single_acceptance_possibly_chosen"
            },
        )
    } else {
        ("Unknown", "prepared_without_vote")
    };

    let c = dir.join(C);
    store::fresh(&c)?;
    meter.copy(&dir.join("case.json"), &c.join("case.json"))?;
    meter.copy(&a.join("prior/base.bin"), &c.join("prior/base.bin"))?;
    meter.copy(&a.join("prior/receipt.json"), &c.join("prior/receipt.json"))?;
    meter.copy(&a.join("prior/fork.json"), &c.join("prior/fork.json"))?;
    meter.copy(
        &issuer.join("prior/accept.json"),
        &c.join("prior/accept.json"),
    )?;
    meter.copy(&issuer.join("prior/seal.json"), &c.join("prior/seal.json"))?;
    meter.copy(&a.join("target/intent.json"), &c.join("target/intent.json"))?;
    for name in [
        "target/proof.json",
        "target/seal.json",
        "target/record.json",
    ] {
        meter.copy(&a.join(name), &c.join(name))?;
    }
    meter.copy(
        &issuer.join("target/stale_backup.json"),
        &c.join("target/stale_backup.json"),
    )?;
    if case.layout == Layout::Tree {
        meter.copy(
            &a.join("target/descriptor.json"),
            &c.join("target/descriptor.json"),
        )?;
    }
    if case.layout == Layout::Image {
        meter.copy(&a.join("target/image.bin"), &c.join("target/image.bin"))?;
    }
    if a_vote.is_some() {
        meter.copy(
            &a.join("target/accept1.json"),
            &c.join("target/accept1.json"),
        )?;
    }
    if let Some(bytes) = &reply_bytes {
        meter.put(&c.join("target/reply.json"), bytes)?;
    }
    let prior_receipt_sha = sha256_hex(&meter.read(&a.join("prior/receipt.json"))?);
    let protected = Protected {
        schema: "qoredb-splice/protected/v1".into(),
        layout: case.layout.name().into(),
        page: case.page,
        verdict: verdict.into(),
        reason: reason.into(),
        possibly_chosen: votes > 0,
        authorized: false,
        fork_sha256,
        prior: PriorState {
            request: case.prior.request.clone(),
            request_sha256: case.prior.request.sha256(),
            seal: prior_seal,
            seal_sha256: prior_seal_sha.clone(),
            body_sha256: prior_body,
            receipt_sha256: prior_receipt_sha,
        },
        target: TargetState {
            request: case.target.request.clone(),
            request_sha256: case.target.request.sha256(),
            intent_sha256: intent.edits_sha256.clone(),
            seal,
            seal_sha256: serve::sha256_of(&seal),
            body_sha256: representation.content_sha256.clone(),
            content_len: representation.content_len,
            answer: representation.answer.clone(),
            answer_sha256: representation.answer_sha256.clone(),
            votes,
            complete: true,
            reply_uncertain: reply_bytes.is_some(),
            reply_sha256: reply_bytes.as_ref().map(|bytes| sha256_hex(bytes)),
        },
        feed: vec![model::FeedEntry::of(
            1,
            &case.prior.request,
            model::PRIOR_VERSION,
            &prior_seal_sha,
        )],
    };
    let protected_bytes = serde_json::to_vec(&protected)?;
    meter.put(&c.join("protected.json"), &protected_bytes)?;
    crate::guard::role(&c, &case, &protected, &mut meter)?;
    if crate::guard::fork(&c, &case, &mut meter)? != protected.fork_sha256 {
        return Err("private fork not copied".into());
    }
    if retry(dir, &case.current, &mut meter)?.is_some() {
        return Err("private evidence released a reply".into());
    }
    meter.mark("protected", votes)?;
    meter.ledger.replay_positions = 3;
    let report = json!({
        "schema":"qoredb-splice/recovery1/v1",
        "verdict":verdict,
        "reason":reason,
        "protected_sha256":sha256_hex(&protected_bytes),
        "case_sha256":sha256_hex(&meter.read(&dir.join("case.json"))?),
        "votes":votes,
        "b_absent":true,
        "sources":{
            "owner_a":true,"owner_b":false,"issuer":true,
            "retired":0,"generator":0,"expected":0,"client_oracle":0
        },
        "replay_positions":meter.ledger.replay_positions,
        "ledger":meter.ledger,
    });
    store::put(&dir.join("recovery1.json"), &serde_json::to_vec(&report)?)?;
    writeln!(
        io::stdout(),
        "{}",
        json!({"event": if votes > 0 {"protected"} else {"unknown"}})
    )?;
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_to_string(&mut line)?;
    Err("recovery crossed its scope boundary uncut".into())
}

pub fn retry(dir: &Path, gate: &Current, meter: &mut Meter) -> Result<Option<Vec<u8>>> {
    let c = dir.join(C);
    let case: model::CaseFile = store::parse(&meter.read(&c.join("case.json"))?)?;
    let protected: Protected = store::parse(&meter.read(&c.join("protected.json"))?)?;
    model::check_case(
        &case,
        &sha256_hex(crate::PLAN),
        &sha256_hex(crate::PROTOCOL),
    )?;
    model::authorize(&protected.target.request, &case.target.request, gate)?;
    let c_receipt = match meter.read_opt(&c.join("target/accept_fresh.json"))? {
        Some(bytes) => bytes,
        None => return Ok(None),
    };
    let d_receipt = match meter.read_opt(&dir.join(D).join("target/accept_fresh.json"))? {
        Some(bytes) => bytes,
        None => return Ok(None),
    };
    let want = |site: u64, replacement: bool| ReceiptSpec {
        site,
        frame: "fresh",
        request: &case.target.request,
        intent_sha256: &protected.target.intent_sha256,
        seal: protected.target.seal,
        seal_sha256: &protected.target.seal_sha256,
        body_sha256: &protected.target.body_sha256,
        policy: gate.policy,
        epoch: gate.epoch,
        order: gate.order,
        replacement,
    };
    store::parse::<Receipt>(&c_receipt)?.check(&want(0, false))?;
    store::parse::<Receipt>(&d_receipt)?.check(&want(1, true))?;
    if protected.authorized || !protected.possibly_chosen || protected.target.votes != 1 {
        return Err("unadmitted private evidence".into());
    }
    for site in [C, D] {
        crate::guard::role(&dir.join(site), &case, &protected, meter)?;
    }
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
    let expected = record::reply(
        &case.target.request,
        protected.target.seal,
        &protected.target.answer,
        &model::feed_sha256(&entries),
    );
    let bytes = serde_json::to_vec(&expected)?;
    for site in [C, D] {
        if let Some(existing) = meter.read_opt(&dir.join(site).join("target/reply.json"))?
            && existing != bytes
        {
            return Err("released reply changed".into());
        }
    }
    if protected
        .target
        .reply_sha256
        .as_ref()
        .is_some_and(|hash| *hash != sha256_hex(&bytes))
    {
        return Err("reachable reply differs from the exact readback".into());
    }
    Ok(Some(bytes))
}
