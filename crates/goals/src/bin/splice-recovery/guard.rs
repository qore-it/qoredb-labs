//! Disk-backed private divergence, vote prerequisites and restored snapshot checks.
use crate::{
    model::{self, CaseFile, Layout},
    record::{Intent, Protected, Representation},
    recover::{self, C, D},
    serve::{self, Answer, Site},
    store::{self, Ledger, Meter, Result},
};
use qoredb_goals::{
    canonical::sha256_hex,
    splice::{Edit, Index, Item, Seal, verify},
};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Private {
    tenant: u64,
    fork: u64,
    predecessor: String,
    change: Edit,
    proof: Vec<Item>,
    seal: Seal,
    body_sha256: String,
    answer: Answer,
}

pub fn put_private(
    site: &Path,
    base: &[u8],
    index: &Index,
    case: &CaseFile,
    meter: &mut Meter,
) -> Result<()> {
    let change = Edit {
        at: 2,
        remove: 5,
        insert: b"ababa".to_vec(),
    };
    let edits = std::slice::from_ref(&change);
    let proof = index.prove(edits)?;
    let seal = verify(case.base_len, Some(index.seal()), case.page, edits, &proof)?;
    let data = serve::splice(base, edits)?;
    let branch = Private {
        tenant: model::TENANT,
        fork: model::FORK + 1,
        predecessor: case.prior.request.sha256(),
        change,
        proof,
        seal,
        body_sha256: sha256_hex(&data),
        answer: Answer::of(&data)?,
    };
    meter.put(&site.join("prior/fork.json"), &serde_json::to_vec(&branch)?)?;
    Ok(())
}

pub fn fork(site: &Path, case: &CaseFile, meter: &mut Meter) -> Result<String> {
    let base = meter.read(&site.join("prior/base.bin"))?;
    let raw = meter.read(&site.join("prior/fork.json"))?;
    let private: Private = store::parse(&raw)?;
    let anchor = Index::build(&base, case.page)?.seal();
    let edits = std::slice::from_ref(&private.change);
    let seal = verify(
        case.base_len,
        Some(anchor),
        case.page,
        edits,
        &private.proof,
    )?;
    let (bytes, expected) = qoredb_goals::splice::oracle::reference(&base, case.page, edits)?;
    let mut cross = case.target.request.clone();
    cross.terms.fork = private.fork;
    if private.tenant != case.current.tenant
        || private.fork != model::FORK + 1
        || private.predecessor != case.prior.request.sha256()
        || bytes == base
        || private.body_sha256 != sha256_hex(&bytes)
        || expected != seal
        || private.seal != seal
        || private.answer != Answer::of(&bytes)?
        || private.answer.count != seal.count
        || !matches!(model::authorize(&cross,&case.target.request,&case.current),Err(e) if e=="wrong_fork")
    {
        return Err("private fork changed or crossed a branch".into());
    }
    Ok(sha256_hex(&raw))
}

pub fn audit_fork(
    dir: &Path,
    case: &CaseFile,
    protected: &Protected,
    audit: &mut Ledger,
) -> Result<String> {
    let mut meter = Meter::new(None)?;
    for site in [C, D] {
        let root = dir.join(site);
        if fork(&root, case, &mut meter)? != protected.fork_sha256
            || sha256_hex(&meter.read(&root.join("prior/base.bin"))?) != protected.prior.body_sha256
        {
            return Err("replacement lost branch or base".into());
        }
    }
    let private: Private = store::parse(&meter.read(&dir.join(C).join("prior/fork.json"))?)?;
    if private.change
        != (Edit {
            at: 2,
            remove: 5,
            insert: b"ababa".to_vec(),
        })
    {
        return Err("unexpected private edit".into());
    }
    audit.merge(&meter.ledger);
    Ok(protected.fork_sha256.clone())
}

pub fn checked(site: &Path, case: &CaseFile, meter: &mut Meter) -> Result<Representation> {
    let intent: Intent = store::parse(&meter.read(&site.join("target/intent.json"))?)?;
    intent.check(&case.target.request)?;
    let record: Representation = store::parse(&meter.read(&site.join("target/record.json"))?)?;
    let base = meter.read(&site.join("prior/base.bin"))?;
    let index = Index::build(&base, case.page)?;
    let proof: Vec<Item> = store::parse(&meter.read(&site.join("target/proof.json"))?)?;
    let expected: Seal = store::parse(&meter.read(&site.join("target/seal.json"))?)?;
    if verify(
        case.base_len,
        Some(index.seal()),
        case.page,
        &intent.edits,
        &proof,
    )? != expected
    {
        return Err("owner cannot derive the protected seal".into());
    }
    let paths = Site {
        base: &site.join("prior/base.bin"),
        descriptor: &site.join("target/descriptor.json"),
        image: &site.join("target/image.bin"),
    };
    if case.layout == Layout::Tree {
        let descriptor = meter.read(paths.descriptor)?;
        if record.descriptor_sha256 != Some(sha256_hex(&descriptor))
            || descriptor
                != serde_json::to_vec(&serve::descriptor(&base, case.page, &intent.edits)?)?
        {
            return Err("unbound direct descriptor".into());
        }
    }
    let actual = serve::serve(case.layout, case.base_len, &intent.edits, paths, meter)?;
    let (bytes, root) = qoredb_goals::splice::oracle::reference(&base, case.page, &intent.edits)?;
    if bytes != actual.bytes
        || root != expected
        || record.base_sha256 != sha256_hex(&base)
        || record.content_sha256 != sha256_hex(&bytes)
        || record.content_len != root.len
        || record.answer != actual.answer
        || record.answer.count != root.count
        || record.answer_sha256 != serve::sha256_of(&actual.answer)
        || record.page != case.page
        || record.layout != case.layout.name()
        || record.replay != actual.replay
        || record.opened_bytes != actual.opened_bytes
    {
        return Err("representation disagrees with protected intent or coverage".into());
    }
    Ok(record)
}

pub fn role(site: &Path, case: &CaseFile, p: &Protected, meter: &mut Meter) -> Result<()> {
    let record = checked(site, case, meter)?;
    let root: Seal = store::parse(&meter.read(&site.join("target/seal.json"))?)?;
    if record.base_sha256 != p.prior.body_sha256
        || record.content_sha256 != p.target.body_sha256
        || record.answer != p.target.answer
        || root != p.target.seal
        || serve::sha256_of(&root) != p.target.seal_sha256
        || record.answer_sha256 != p.target.answer_sha256
        || !p.target.complete
    {
        return Err("uncommitted owner representation".into());
    }
    Ok(())
}

pub fn replace_prior(
    c: &Path,
    d: &Path,
    case: &CaseFile,
    p: &Protected,
    meter: &mut Meter,
) -> Result<()> {
    if fork(c, case, meter)? != p.fork_sha256 {
        return Err("private branch binding changed".into());
    }
    for name in [
        "case.json",
        "prior/base.bin",
        "prior/receipt.json",
        "prior/accept.json",
        "prior/seal.json",
        "prior/fork.json",
    ] {
        meter.copy(&c.join(name), &d.join(name))?;
        if meter.read(&c.join(name))? != meter.read(&d.join(name))? {
            return Err("prior copy changed".into());
        }
    }
    if fork(d, case, meter)? != p.fork_sha256 {
        return Err("replacement lost fork".into());
    }
    Ok(())
}

pub fn snapshot(dir: &Path, case: &CaseFile, answer: &[u8]) -> Result<Ledger> {
    let root = dir.join("snapshot");
    store::fresh(&root)?;
    let mut m = Meter::new(None)?;
    for site in [C, D] {
        for path in store::files(&dir.join(site))? {
            m.copy(&path, &root.join(path.strip_prefix(dir)?))?;
        }
    }
    if recover::retry(&root, &case.current, &mut m)?.as_deref() != Some(answer)
        || !matches!(recover::retry(&root,&model::withdrawn(),&mut m),Err(e) if e.to_string()=="retired_grant")
    {
        return Err("pre-withdrawal snapshot bypassed the current fence".into());
    }
    Ok(m.ledger)
}
