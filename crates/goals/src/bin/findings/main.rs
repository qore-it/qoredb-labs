//! Offline, read-only research lookup over the Labs checkout.
mod catalog;
mod lineage;
mod search;
#[cfg(test)]
mod tests;

use catalog::{Card, Catalog, Result};
use serde_json::json;
use std::{collections::BTreeSet, env, path::Path, process::ExitCode};

const HELP: &str = "cargo findings [WORDS...] [--track R1..R7] [--goal G01..G09] [--status STATUS]
               [--family SLUG] [--id ID] [--limit N | --all] [--json]
cargo findings --review FAMILY [--json]     stop on prior work, across all tracks
cargo findings --docs WORDS... [--limit N | --all] [--json]
cargo findings --check [--json]             validate records, links and prior work

No arguments: track index and active plans. All words must match.
Statuses: planned, control, pivot, equivalent, blocked, refine.
Exit 3: review prior work before repeating. Exit 1: invalid input or catalog.
An empty result does not prove novelty. See docs/research-memory.md.";

#[derive(Default)]
struct Options {
    check: bool,
    docs: bool,
    json: bool,
    all: bool,
    limit: Option<usize>,
    review: Option<String>,
    id: Option<String>,
    track: Option<String>,
    goal: Option<String>,
    family: Option<String>,
    status: Option<String>,
    query: Vec<String>,
}

impl Options {
    fn parse(args: Vec<String>) -> Result<Self> {
        let mut args = args.into_iter();
        let mut opt = Self::default();
        let mut used = BTreeSet::new();
        while let Some(arg) = args.next() {
            if !arg.starts_with('-') {
                opt.query.push(arg);
                continue;
            }
            if !used.insert(arg.clone()) {
                return Err(format!("duplicate option {arg}"));
            }
            let mut next = || {
                args.next()
                    .filter(|s| !s.starts_with('-') && !s.trim().is_empty())
                    .ok_or_else(|| format!("{arg} needs a value"))
            };
            match arg.as_str() {
                "--check" => opt.check = true,
                "--docs" => opt.docs = true,
                "--all" => opt.all = true,
                "--json" => opt.json = true,
                "--limit" => {
                    opt.limit = Some(
                        next()?
                            .parse::<usize>()
                            .ok()
                            .filter(|n| *n > 0)
                            .ok_or("expected positive --limit")?,
                    )
                }
                "--review" => opt.review = Some(next()?.to_lowercase()),
                "--track" => opt.track = Some(next()?.to_uppercase()),
                "--goal" => opt.goal = Some(next()?.to_uppercase()),
                "--family" => opt.family = Some(next()?.to_lowercase()),
                "--id" => opt.id = Some(next()?.to_lowercase()),
                "--status" => opt.status = Some(next()?.to_lowercase()),
                _ => return Err(format!("unknown option {arg}")),
            }
        }
        let filtered = opt.track.is_some()
            || opt.goal.is_some()
            || opt.family.is_some()
            || opt.status.is_some()
            || opt.id.is_some();
        if (opt.check || opt.review.is_some())
            && (opt.docs || filtered || opt.limit.is_some() || opt.all || !opt.query.is_empty())
            || opt.check && opt.review.is_some()
            || opt.docs && filtered
            || opt.all && opt.limit.is_some()
        {
            return Err("incompatible options; see cargo findings --help".into());
        }
        if opt.goal.as_deref().is_some_and(|s| !catalog::goal(s))
            || opt
                .track
                .as_ref()
                .is_some_and(|s| !matches!(s.as_bytes(), [b'R', b'1'..=b'7']))
            || opt
                .status
                .as_ref()
                .is_some_and(|s| !catalog::STATUSES.contains(&s.as_str()))
            || [&opt.id, &opt.family, &opt.review]
                .into_iter()
                .flatten()
                .any(|s| !catalog::slug(s))
        {
            return Err("invalid track, goal, status or lowercase hyphenated ID/family".into());
        }
        let raw = opt.review.clone().unwrap_or_else(|| opt.query.join(" "));
        let tokens = search::words(&raw);
        if (opt.docs || !opt.query.is_empty()) && tokens.is_empty() {
            return Err("provide search words".into());
        }
        opt.query = tokens;
        Ok(opt)
    }

    fn cap(&self) -> usize {
        if self.review.is_some() || self.all {
            usize::MAX
        } else {
            self.limit.unwrap_or(if self.json { usize::MAX } else { 6 })
        }
    }

    fn accepts(&self, c: &Card) -> bool {
        self.track.as_ref().is_none_or(|v| c.tracks.contains(v))
            && self.goal.as_ref().is_none_or(|v| c.goals.contains(v))
            && self.status.as_ref().is_none_or(|v| v == &c.disposition)
            && self.family.as_ref().is_none_or(|v| v == &c.family)
            && self.id.as_ref().is_none_or(|v| named(c, v))
    }
}

fn named(c: &Card, id: &str) -> bool {
    id == c.id
        || (id.starts_with("arch-d") && c.architecture.is_some() && c.terms.iter().any(|s| s == id))
}

fn overview(c: &Catalog, opt: &Options) -> String {
    let plans = c
        .cards
        .values()
        .filter(|r| r.disposition == "planned")
        .collect::<Vec<_>>();
    let closed = c.cards.len() - plans.len();
    if opt.json {
        return json!({"schema":"qoredb-labs/findings/v1","mode":if opt.check{"check"}else{"overview"},
            "valid":true,"tracks":c.tracks,"findings":closed,"design_notes":c.designs,
            "plans":plans,"qualification_evidence":false}).to_string();
    }
    let mut out = format!(
        "Research memory: {closed} findings ({} published design notes), {} active plans, 7 tracks.\n",
        c.designs,
        plans.len()
    );
    if opt.check {
        return format!(
            "{out}Catalog, references and revisit chains valid. Not a novelty or qualification check."
        );
    }
    for t in &c.tracks {
        let count = c
            .cards
            .values()
            .filter(|r| r.tracks.contains(&t.id))
            .count();
        out.push_str(&format!(
            "{}  {:<38} {:<12} {count} records\n",
            t.id,
            t.name,
            t.goals.join(" ")
        ));
    }
    for plan in plans {
        out.push_str(&format!(
            "Planned: {} · {} · {}\n",
            plan.id, plan.title, plan.plan
        ));
    }
    out.push_str(
        "Start: docs/research-tracks.md · cargo findings \"retry misses\" · cargo findings --help",
    );
    out
}

fn show(c: &Card, full: bool, head: bool) -> String {
    let short = |text: &str| {
        if full || text.chars().count() <= 215 {
            text.to_string()
        } else {
            format!("{}…", text.chars().take(214).collect::<String>())
        }
    };
    let mut out = format!(
        "\n{} [{}] {} · {} · {}\n  {} · {}\n",
        c.id,
        c.disposition,
        c.title,
        c.tracks.join("/"),
        c.goals.join("/"),
        c.family,
        c.location
    );
    if full {
        out.push_str(&format!("  Control: {}\n", c.control));
        if let Some(arch) = &c.architecture {
            out.push_str(&format!("  Architecture: {arch}\n"));
        }
    }
    if !c.changed_context.is_empty() {
        out.push_str(&format!("  Changed: {}\n", short(&c.changed_context)));
    }
    if !c.finding.is_empty() {
        out.push_str(&format!(
            "  Result: {}\n  Reopen if: {}\n",
            short(&c.finding),
            short(&c.reopen_if)
        ));
    }
    if full {
        if !c.prior.is_empty() {
            out.push_str(&format!("  Prior: {}\n", c.prior.join(", ")));
        }
        if !c.plan.is_empty() {
            out.push_str(&format!("  Plan: {}\n", c.plan));
        }
        if head {
            out.push_str("  Current family head\n");
        }
    }
    out
}

fn search(c: &Catalog, opt: &Options) -> Result<(u8, String)> {
    if let Some(id) = &opt.id
        && !c.cards.values().any(|r| named(r, id))
    {
        return Err(format!("unknown finding: {id}"));
    }
    let review = opt.review.is_some();
    let exact = if review {
        search::families(&c.cards, &opt.query)
    } else {
        BTreeSet::new()
    };
    let mut matches = vec![];
    for card in c.cards.values().filter(|v| opt.accepts(v)) {
        if !exact.is_empty() {
            if exact.contains(&card.family) {
                matches.push((0, card));
            }
        } else if let Some(score) = search::score(card, &opt.query) {
            matches.push((score, card));
        }
    }
    let superseded = c
        .cards
        .values()
        .flat_map(|r| r.prior.iter().filter(|id| c.cards[*id].family == r.family))
        .collect::<BTreeSet<_>>();
    matches.sort_by_key(|(score, r)| {
        (
            std::cmp::Reverse(*score),
            superseded.contains(&r.id),
            r.disposition != "planned",
            r.historical,
            &r.id,
        )
    });
    let total = matches.len();
    let stop = review && total != 0;
    let shown = matches
        .iter()
        .take(opt.cap())
        .map(|(_, r)| *r)
        .collect::<Vec<_>>();
    let heads = shown
        .iter()
        .filter(|r| !superseded.contains(&r.id))
        .map(|r| &r.id)
        .collect::<Vec<_>>();
    let warning = if stop && exact.is_empty() {
        "Related matches: stop and compare the actual mechanisms before choosing a family."
    } else if stop {
        "Prior work or active plan: stop. Reuse it or cite the current heads and document a material change."
    } else if review {
        "No exact family match. Review related mechanisms and search --docs; this is not evidence of novelty."
    } else if total == 0 {
        "No catalog match. Try other vocabulary and --docs; absence of a match is not novelty."
    } else {
        ""
    };
    let text = if opt.json {
        json!({"schema":"qoredb-labs/findings/v1","mode":if review{"review"}else{"search"},
            "total":total,"returned":shown.len(),"results":shown,"heads":heads,
            "stop":stop,"message":warning,"qualification_evidence":false})
        .to_string()
    } else {
        let mut out = format!("{} of {total} records.\n", shown.len());
        if !warning.is_empty() {
            out.push_str(warning);
            out.push('\n');
        }
        for r in &shown {
            out.push_str(&show(
                r,
                review || opt.id.is_some() || total == 1,
                heads.contains(&&r.id),
            ));
        }
        if total > shown.len() {
            out.push_str("\nUse --all for remaining matches.");
        }
        if !review && total > 1 {
            out.push_str(" Use --id ID for the full record and control.");
        }
        out
    };
    Ok((if stop { 3 } else { 0 }, text))
}

fn run(root: &Path, args: Vec<String>) -> Result<(u8, String)> {
    if args == ["--help"] || args == ["-h"] {
        return Ok((0, HELP.into()));
    }
    let opt = Options::parse(args)?;
    if opt.docs {
        let mut hits = search::passages(root, &opt.query)?;
        let total = hits.len();
        hits.truncate(opt.cap());
        if opt.json {
            return Ok((
                0,
                json!({"mode":"docs","total":total,"returned":hits.len(),"results":hits})
                    .to_string(),
            ));
        }
        let mut out = format!(
            "{} of {total} passages (includes plans; check sources).",
            hits.len()
        );
        for hit in hits {
            out.push_str(&format!(
                "\n{}:{} · {}\n  {}\n",
                hit.source, hit.line, hit.heading, hit.excerpt
            ));
        }
        return Ok((0, out));
    }
    let c = catalog::load(root)?;
    if opt.check
        || (opt.query.is_empty()
            && opt.id.is_none()
            && opt.goal.is_none()
            && opt.track.is_none()
            && opt.family.is_none()
            && opt.status.is_none()
            && !opt.all
            && opt.limit.is_none())
    {
        return Ok((0, overview(&c, &opt)));
    }
    search(&c, &opt)
}

fn main() -> ExitCode {
    let args = env::args().skip(1).collect();
    match env::current_dir()
        .map_err(|e| e.to_string())
        .and_then(|p| run(&p, args))
    {
        Ok((code, out)) => {
            println!("{}", out.trim_end());
            ExitCode::from(code)
        }
        Err(e) => {
            eprintln!("findings: {e}");
            ExitCode::FAILURE
        }
    }
}
