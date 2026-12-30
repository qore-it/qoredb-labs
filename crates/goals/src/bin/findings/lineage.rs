//! A preflight is a stop signal, not an authority to run a study.
use super::catalog::{Card, Cards, Result, public_file};
use super::search::words;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub const BOUNDARY: &str = "<!-- Pre-programme verification history below; keep this boundary. -->";

fn cited(cards: &Cards, verification: &str) -> Result<BTreeSet<String>> {
    let (recent, tail) = verification
        .split_once(BOUNDARY)
        .ok_or("missing verification history boundary")?;
    if tail.contains(BOUNDARY) {
        return Err("duplicate verification boundary".into());
    }
    let mut seen = BTreeSet::new();
    for section in recent.split("\n## ").skip(1) {
        let title = section.lines().next().unwrap_or_default();
        let declarations = section
            .lines()
            .filter(|s| s.starts_with("Findings: ") || s.starts_with("Infrastructure: "))
            .collect::<Vec<_>>();
        if declarations.len() != 1
            || declarations[0]
                .split_once(": ")
                .unwrap()
                .1
                .trim()
                .is_empty()
        {
            return Err(format!(
                "verification '{title}' needs one Findings: id list or Infrastructure: reason"
            ));
        }
        if let Some(ids) = declarations[0].strip_prefix("Findings: ") {
            for id in ids.split(',').map(str::trim) {
                if cards.get(id).is_none_or(|r| r.disposition == "planned") {
                    return Err(format!(
                        "verification '{title}' cites unknown or unfinished finding {id}"
                    ));
                }
                seen.insert(id.to_owned());
            }
        }
    }
    Ok(seen)
}

fn unique(seen: &mut BTreeSet<String>, field: &str, value: &str, id: &str) -> Result<()> {
    if !seen.insert(value.to_owned()) {
        return Err(format!("{id}: duplicate {field}: {value}"));
    }
    Ok(())
}

fn context(root: &Path, card: &Card, cards: &Cards) -> Result<()> {
    let id = &card.id;
    if !card.plan.starts_with("docs/research/") || !card.plan.ends_with(".md") {
        return Err(format!("{id}: missing public plan under docs/research/"));
    }
    let plan = public_file(root, &card.plan)?;
    if card.disposition != "planned"
        && (card.source == card.plan || card.detail.trim() == plan.trim())
    {
        return Err(format!("{id}: cite new evidence, not the plan"));
    }
    let why = words(&card.changed_context);
    if why.len() < 4 || why == words(&card.title) || why == words(&card.control) {
        return Err(format!(
            "{id}: describe the material change in changed_context"
        ));
    }
    let mut seen = BTreeSet::new();
    for previous in &card.prior {
        unique(&mut seen, "prior", previous, id)?;
        let old = cards
            .get(previous)
            .ok_or_else(|| format!("{id}: unknown prior {previous}"))?;
        if old.id == *id || old.disposition == "planned" {
            return Err(format!(
                "{id}: cannot cite itself or unfinished plan {previous}"
            ));
        }
        if why == words(&old.changed_context)
            || why == words(&old.reopen_if)
            || why == words(&old.finding)
        {
            return Err(format!(
                "{id}: describe what changed, not the text from {previous}"
            ));
        }
        if card.source == old.source || card.detail.trim() == old.detail.trim() {
            return Err(format!("{id}: reused evidence from {previous}"));
        }
    }
    for key in [&card.family, &card.id, &card.title] {
        let query = words(key);
        for old in cards.values().filter(|c| c.family != card.family) {
            if super::search::identity(old, &query) {
                return Err(format!(
                    "{id}: {key} already names {}; use family {}",
                    old.id, old.family
                ));
            }
        }
    }
    Ok(())
}

// Independent work can branch across families. A family itself has
// one active owner; its first follow-up cites all legacy alternatives.
fn chains(cards: &Cards) -> Result<()> {
    let mut groups = BTreeMap::<&str, Vec<&Card>>::new();
    for c in cards.values() {
        groups.entry(&c.family).or_default().push(c);
    }
    for (family, rows) in groups {
        let mut heads = rows
            .iter()
            .filter(|c| c.historical)
            .map(|c| &c.id)
            .collect::<BTreeSet<_>>();
        let mut pending = rows
            .iter()
            .filter(|c| !c.historical)
            .copied()
            .collect::<Vec<_>>();
        while !pending.is_empty() {
            let prior = |c: &Card| {
                c.prior
                    .iter()
                    .filter(|id| cards[*id].family == family)
                    .cloned()
                    .collect::<BTreeSet<_>>()
            };
            let eligible = pending
                .iter()
                .filter(|c| prior(c).iter().eq(heads.iter().copied()))
                .copied()
                .collect::<Vec<_>>();
            if eligible.len() != 1 {
                let ids = pending.iter().map(|c| c.id.as_str()).collect::<Vec<_>>();
                return Err(format!(
                    "{family}: stale, competing or unlinked work {ids:?}; cite current family head(s) {heads:?}"
                ));
            }
            let next = eligible[0];
            heads = BTreeSet::from([&next.id]);
            pending.retain(|c| c.id != next.id);
        }
    }
    // Cross-family citations must be acyclic as well.
    let mut remaining = cards.keys().collect::<BTreeSet<_>>();
    while !remaining.is_empty() {
        let ready = remaining
            .iter()
            .filter(|id| cards[**id].prior.iter().all(|p| !remaining.contains(p)))
            .copied()
            .collect::<Vec<_>>();
        if ready.is_empty() {
            return Err(format!("cycle among prior findings {remaining:?}"));
        }
        for id in ready {
            remaining.remove(id);
        }
    }
    Ok(())
}

pub fn validate(root: &Path, cards: &Cards) -> Result<()> {
    let seen = cited(cards, &public_file(root, "docs/verification.md")?)?;
    let mut sources = BTreeSet::new();
    let mut plans = BTreeSet::new();
    let mut documents = BTreeMap::new();
    for c in cards.values().filter(|r| r.historical) {
        documents.insert(c.detail.split_whitespace().collect::<Vec<_>>(), &c.id);
    }
    for c in cards.values() {
        if !c.source.is_empty() {
            unique(&mut sources, "source", &c.source, &c.id)?;
        }
        if c.historical {
            if c.disposition == "planned" || !c.prior.is_empty() || !c.plan.is_empty() {
                return Err(format!("{}: do not append plans to a legacy catalog", c.id));
            }
            continue;
        }
        unique(&mut plans, "plan", &c.plan, &c.id)?;
        context(root, c, cards)?;
        if let Some(prior) = documents.insert(c.detail.split_whitespace().collect(), &c.id) {
            return Err(format!(
                "{}: same document as {prior}, not a new plan or finding",
                c.id
            ));
        }
        if c.disposition != "planned" && !seen.contains(&c.id) {
            return Err(format!(
                "{}: missing Findings: link in docs/verification.md",
                c.id
            ));
        }
    }
    if let Some(reused) = sources.intersection(&plans).next() {
        return Err(format!("reused plan as evidence: {reused}"));
    }
    chains(cards)
}
