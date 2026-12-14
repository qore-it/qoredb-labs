//! Issuer process: store one authority, vote, reach a reply, then stop.

use crate::model::{self, BASE_SEED, Cut, Layout, PRIOR_VERSION, Shape, TARGET_VERSION};
use crate::record::{self, Intent, Representation};
use crate::serve::{self, Site};
use crate::store::{self, Meter, Result};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::ingress::body;
use qoredb_goals::splice::{Index, fixture, verify};
use serde_json::json;
use std::io::{self, Write};
use std::path::Path;

pub const PRIOR_INTENT_SHA: &str = "qoredb-splice/prior-intent/v1";

fn barrier() -> Result<()> {
    writeln!(io::stdout(), "{}", json!({"event":"boundary"}))?;
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Err("publisher crossed its commanded boundary uncut".into())
}

pub fn child(dir: &Path, layout_text: &str, cut_text: &str, shape_text: &str) -> Result<()> {
    let layout = Layout::ALL
        .into_iter()
        .find(|item| item.name() == layout_text)
        .ok_or(format!("unknown layout {layout_text}"))?;
    let cut = Cut::parse(cut_text)?;
    let shape = Shape::parse(shape_text)?;
    let mut meter = Meter::new(Some(dir.join("issuer/journal.jsonl")))?;
    let case: model::CaseFile = store::parse(&meter.read(&dir.join("case.json"))?)?;
    model::check_case(
        &case,
        &sha256_hex(crate::PLAN),
        &sha256_hex(crate::PROTOCOL),
    )?;
    if case.layout != layout {
        return Err("layout differs from the case binding".into());
    }

    let issuer = dir.join("issuer");
    let a = dir.join("vA");
    let b = dir.join("vB");
    for path in [
        a.join("prior"),
        a.join("target"),
        b.join("prior"),
        b.join("target"),
        issuer.join("prior"),
        issuer.join("target"),
    ] {
        store::ensure_dir(&path)?;
    }

    let base = body(BASE_SEED);
    let index = Index::build(&base, case.page).map_err(|error| format!("index: {error}"))?;
    let prior_seal = index.seal();
    if prior_seal.len != base.len() as u32 || prior_seal.count != serve::count_aba(&base) {
        return Err("index seal does not summarize the base".into());
    }
    let edits = fixture(shape.name(), BASE_SEED).map_err(|error| format!("fixture: {error}"))?;
    let content = serve::splice(&base, &edits)?;
    let proof = index
        .prove(&edits)
        .map_err(|error| format!("proof: {error}"))?;
    let target_seal = verify(
        base.len() as u32,
        Some(prior_seal),
        case.page,
        &edits,
        &proof,
    )
    .map_err(|error| format!("verify: {error}"))?;
    if target_seal.len as usize != content.len() || target_seal.count != serve::count_aba(&content)
    {
        return Err("target seal disagrees with independently spliced content".into());
    }
    let intent = Intent::of(&case.target.request, &edits)?;

    let prior_receipt = record::receipt(record::ReceiptSpec {
        site: 0,
        frame: "prior",
        request: &case.prior.request,
        intent_sha256: PRIOR_INTENT_SHA,
        seal: prior_seal,
        seal_sha256: &serve::sha256_of(&prior_seal),
        body_sha256: &sha256_hex(&base),
        policy: model::POLICY_PRIOR,
        epoch: model::EPOCH_PRIOR,
        order: model::ORDER_PRIOR,
        replacement: false,
    });
    for site in [a.clone(), b.clone()] {
        crate::guard::put_private(&site, &base, &index, &case, &mut meter)?;
        meter.put(&site.join("prior/base.bin"), &base)?;
        let mut receipt = prior_receipt.clone();
        receipt.site = if site == a { 0 } else { 1 };
        meter.put(
            &site.join("prior/receipt.json"),
            &serde_json::to_vec(&receipt)?,
        )?;
    }
    meter.put(
        &issuer.join("prior/accept.json"),
        &serde_json::to_vec(&prior_receipt)?,
    )?;
    meter.put(
        &issuer.join("prior/seal.json"),
        &serde_json::to_vec(&prior_seal)?,
    )?;
    meter.mark("prior", 1)?;

    let intent_bytes = serde_json::to_vec(&intent)?;
    for site in [&a, &b, &issuer] {
        meter.put(&site.join("target/intent.json"), &intent_bytes)?;
    }
    meter.put(
        &issuer.join("target/proof.json"),
        &serde_json::to_vec(&proof)?,
    )?;
    meter.put(
        &issuer.join("target/seal.json"),
        &serde_json::to_vec(&target_seal)?,
    )?;
    let descriptor = if layout == Layout::Tree {
        let value = serve::descriptor(&base, case.page, &edits)?;
        meter.put(
            &issuer.join("target/descriptor.json"),
            &serde_json::to_vec(&value)?,
        )?;
        Some(value)
    } else {
        None
    };
    if layout == Layout::Image {
        for site in [&a, &b] {
            meter.put(&site.join("target/image.bin"), &content)?;
        }
    }
    let site = Site {
        base: &a.join("prior/base.bin"),
        descriptor: &issuer.join("target/descriptor.json"),
        image: &a.join("target/image.bin"),
    };
    let served = serve::serve(layout, case.base_len, &edits, site, &mut meter)?;
    if served.bytes != content {
        return Err("the selected authority does not reproduce the spliced content".into());
    }
    let representation = Representation {
        schema: "qoredb-splice/record/v1".into(),
        layout: layout.name().into(),
        page: case.page,
        base_len: base.len() as u32,
        base_sha256: sha256_hex(&base),
        content_len: content.len() as u32,
        content_sha256: sha256_hex(&content),
        answer: served.answer.clone(),
        answer_sha256: serve::sha256_of(&served.answer),
        opened_bytes: served.opened_bytes,
        replay: served.replay,
        descriptor_sha256: descriptor.as_ref().map(serve::sha256_of),
        image_sha256: (layout == Layout::Image).then(|| sha256_hex(&content)),
    };
    meter.put(
        &issuer.join("target/record.json"),
        &serde_json::to_vec(&representation)?,
    )?;
    model::authorize(&case.target.request, &case.target.request, &case.current)?;
    for site in [&a, &b] {
        for name in ["proof.json", "seal.json", "record.json", "descriptor.json"] {
            if name == "descriptor.json" && layout != Layout::Tree {
                continue;
            }
            let name = Path::new("target").join(name);
            meter.copy(&issuer.join(&name), &site.join(&name))?;
        }
        if crate::guard::checked(site, &case, &mut meter)? != representation {
            return Err("unverified owner before acceptance".into());
        }
    }
    let prior_entry = model::FeedEntry::of(
        1,
        &case.prior.request,
        PRIOR_VERSION,
        &serve::sha256_of(&prior_seal),
    );
    let target_entry = model::FeedEntry::of(
        2,
        &case.target.request,
        TARGET_VERSION,
        &serve::sha256_of(&target_seal),
    );
    let feed_sha256 = model::feed_sha256(&model::feed(&prior_entry, Some(&target_entry)));
    meter.put(
        &issuer.join("target/stale_backup.json"),
        &serde_json::to_vec(&prior_receipt)?,
    )?;
    meter.mark("prepared", 1)?;
    if cut == Cut::Prepared {
        record_publisher(dir, &mut meter, layout, cut, shape, &representation)?;
        return barrier();
    }

    let a_vote = record::receipt(record::ReceiptSpec {
        site: 0,
        frame: "target",
        request: &case.target.request,
        intent_sha256: &intent.edits_sha256,
        seal: target_seal,
        seal_sha256: &serve::sha256_of(&target_seal),
        body_sha256: &sha256_hex(&content),
        policy: model::POLICY_CURRENT,
        epoch: model::EPOCH_CURRENT,
        order: model::ORDER_TARGET,
        replacement: false,
    });
    meter.put(
        &a.join("target/accept1.json"),
        &serde_json::to_vec(&a_vote)?,
    )?;
    meter.mark("vote_one", 1)?;
    if cut == Cut::One {
        record_publisher(dir, &mut meter, layout, cut, shape, &representation)?;
        return barrier();
    }
    let b_vote = record::receipt(record::ReceiptSpec {
        site: 1,
        frame: "target",
        request: &case.target.request,
        intent_sha256: &intent.edits_sha256,
        seal: target_seal,
        seal_sha256: &serve::sha256_of(&target_seal),
        body_sha256: &sha256_hex(&content),
        policy: model::POLICY_CURRENT,
        epoch: model::EPOCH_CURRENT,
        order: model::ORDER_TARGET,
        replacement: false,
    });
    meter.put(
        &b.join("target/accept2.json"),
        &serde_json::to_vec(&b_vote)?,
    )?;
    meter.mark("vote_both", 1)?;
    if cut == Cut::Both {
        record_publisher(dir, &mut meter, layout, cut, shape, &representation)?;
        return barrier();
    }
    let value = record::reply(
        &case.target.request,
        target_seal,
        &served.answer,
        &feed_sha256,
    );
    meter.put(
        &issuer.join("target/reply.json"),
        &serde_json::to_vec(&value)?,
    )?;
    meter.mark("reply", 1)?;
    record_publisher(dir, &mut meter, layout, cut, shape, &representation)?;
    barrier()
}

fn record_publisher(
    dir: &Path,
    meter: &mut Meter,
    layout: Layout,
    cut: Cut,
    shape: Shape,
    representation: &Representation,
) -> Result<()> {
    let value = json!({
        "schema":"qoredb-splice/publisher/v1",
        "layout":layout.name(),"cut":cut.name(),"shape":shape.name(),
        "phase":cut.name(),
        "opened_bytes":representation.opened_bytes,
        "replay":representation.replay,
        "ledger":meter.ledger,
    });
    store::put(&dir.join("publisher.json"), &serde_json::to_vec(&value)?)?;
    Ok(())
}
