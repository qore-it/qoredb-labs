//! Internal transition plan, proof shape and link-ownership validation.
use super::codec::Capsule;
use super::delta;
use super::format::{Link, Result, Root, need};
use super::store::Meter;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Proof {
    Append(Capsule),
    Settle,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Plan {
    pub(crate) before: Root,
    pub(crate) after: Root,
    pub(crate) policy: u64,
    pub(crate) proof: Proof,
    pub(crate) created: Vec<Link>,
    pub(crate) superseded: Vec<Link>,
}

pub(crate) fn referenced(root: &Root) -> BTreeSet<u32> {
    let mut files = BTreeSet::new();
    files.extend(root.tape.iter().map(|link| link.file));
    files.extend(root.pages.iter().map(|page| page.link.file));
    files.extend(root.corrections.iter().map(|corr| corr.link.file));
    files
}

fn root_links(root: &Root) -> Vec<Link> {
    let mut links = Vec::new();
    links.extend(root.tape.iter().copied());
    links.extend(root.pages.iter().map(|page| page.link));
    links.extend(root.corrections.iter().map(|corr| corr.link));
    links
}

pub(crate) fn validate_plan(cold: &Path, plan: &Plan, m: &mut Meter) -> Result<()> {
    let before_links: BTreeMap<u32, Link> = root_links(&plan.before)
        .into_iter()
        .map(|link| (link.file, link))
        .collect();
    let after_links: BTreeMap<u32, Link> = root_links(&plan.after)
        .into_iter()
        .map(|link| (link.file, link))
        .collect();
    let mut created_map = BTreeMap::new();
    for link in &plan.created {
        need(
            created_map.insert(link.file, *link).is_none(),
            "duplicate created",
        )?;
        need(
            !before_links.contains_key(&link.file),
            "created in predecessor",
        )?;
    }
    for (file, link) in &after_links {
        if let Some(old) = before_links.get(file) {
            need(*old == *link, "unrecorded change")?;
        } else {
            need(created_map.get(file) == Some(link), "unowned link")?;
        }
    }
    for (file, link) in &created_map {
        need(after_links.get(file) == Some(link), "orphan created")?;
    }
    let removed = before_links
        .keys()
        .filter(|k| !after_links.contains_key(k))
        .copied()
        .collect::<BTreeSet<_>>();
    let retired = plan
        .superseded
        .iter()
        .map(|link| link.file)
        .collect::<BTreeSet<_>>();
    need(
        removed == retired && removed.len() == plan.superseded.len(),
        "retirement set",
    )?;
    need(
        plan.superseded.iter().all(|link| {
            before_links.get(&link.file) == Some(link)
                && !after_links.contains_key(&link.file)
                && !created_map.contains_key(&link.file)
        }),
        "bad retirement",
    )?;
    match plan.proof {
        Proof::Append(cap) => {
            need(
                plan.after.coverage() == plan.before.coverage() + 1,
                "append coverage",
            )?;
            need(
                cap.position == plan.before.coverage() + 1,
                "append position",
            )?;
            need(plan.after.through == plan.before.through, "append through")?;
            need(
                plan.after.front.len() == plan.before.front.len() + 1,
                "append front",
            )?;
            need(
                plan.after.front[..plan.before.front.len()] == plan.before.front[..],
                "unrelated front",
            )?;
            delta::append(cold, &plan.before, &plan.after, cap, m)?;
        }
        Proof::Settle => {
            need(
                plan.after.coverage() == plan.before.coverage()
                    && plan.after.through == plan.before.coverage()
                    && plan.after.front.is_empty(),
                "settle shape",
            )?;
            need(
                plan.after.tape == plan.before.tape
                    && plan.after.pages == plan.before.pages
                    && plan.after.corrections == plan.before.corrections,
                "settle data",
            )?;
            need(
                plan.created.is_empty() && plan.superseded.is_empty(),
                "settle files",
            )?;
            delta::settle(cold, &plan.before, &plan.after, m)?;
        }
    }
    Ok(())
}
