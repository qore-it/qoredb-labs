use super::catalog::{Card, Cards, Result, files, public_file};
use serde::Serialize;
use std::{collections::BTreeSet, path::Path};

// Only spelling and explicit local vocabulary. Match evidence irrespective
// of verdict; a successful result is not a more relevant one.
pub fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(|s| {
            let word = s.to_lowercase();
            match word.as_str() {
                "retries" | "retrying" | "idempotency" | "idempotent" => "retry",
                "receipts" | "outcomes" | "outcome" => "receipt",
                "misses" | "negative" | "negatives" | "absence" => "miss",
                "compacting" | "compactor" | "compaction" => "compact",
                "indices" | "indexes" | "indexing" | "reindex" | "reindexing" => "index",
                "fts" | "searchable" | "searching" => "search",
                "optimisation" | "optimisations" | "optimizations" => "optimization",
                "authorization" | "authorisation" => "authorization",
                "acknowledgements" | "acknowledgement" | "acknowledgment" | "acks" => "ack",
                "branches" | "branching" | "forks" | "fork" => "branch",
                "writes" | "writing" => "write",
                "reads" | "reading" => "read",
                "transactions" => "transaction",
                "ranked" | "ranking" => "rank",
                "streams" | "streaming" | "subscriptions" => "stream",
                "repairs" | "rebuilding" | "rebuild" => "repair",
                "failures" => "failure",
                "runs" => "run",
                "queues" => "queue",
                "durability" => "durable",
                "ai" | "learned" => "ml",
                _ => return word,
            }
            .into()
        })
        .collect()
}

pub fn identity(c: &Card, q: &[String]) -> bool {
    [&c.id, &c.family, &c.title]
        .into_iter()
        .chain(&c.terms)
        .any(|s| {
            let mut parts = words(s);
            if parts.len() != q.len() {
                return false;
            }
            parts.sort();
            let mut key = q.to_vec();
            key.sort();
            parts == key
        })
}

pub fn families(cards: &Cards, q: &[String]) -> BTreeSet<String> {
    cards
        .values()
        .filter(|c| identity(c, q))
        .map(|c| c.family.clone())
        .collect()
}

fn rank(query: &[String], primary: &str, body: &str) -> Option<usize> {
    let main = words(primary);
    let mut extra = None;
    let mut hits = 0;
    for word in query {
        if main.contains(word) {
            hits += 1;
        } else if !extra.get_or_insert_with(|| words(body)).contains(word) {
            return None;
        }
    }
    let adjacent = main.windows(query.len()).any(|w| w == query);
    Some(hits * 5 + usize::from(adjacent) * 10)
}

pub fn score(c: &Card, query: &[String]) -> Option<usize> {
    if query.is_empty() {
        return Some(0);
    }
    if words(&c.id) == query {
        return Some(1_000);
    }
    if identity(c, query) {
        return Some(500);
    }
    let main = format!("{} {} {} {}", c.id, c.family, c.title, c.terms.join(" "));
    let summary = format!(
        "{} {} {} {}",
        c.finding, c.control, c.reopen_if, c.changed_context
    );
    if let Some(s) = rank(query, &main, &summary) {
        return Some(60 + s);
    }
    rank(query, &main, &format!("{summary} {}", c.detail))
}

#[derive(Serialize)]
pub struct Passage {
    pub source: String,
    pub line: usize,
    pub heading: String,
    pub excerpt: String,
    #[serde(skip)]
    rank: usize,
}

pub fn passages(root: &Path, q: &[String]) -> Result<Vec<Passage>> {
    let mut out = vec![];
    let mut names = files(root, "docs", ".md", true)?;
    names.push("README.md".into());
    for source in names {
        let raw = public_file(root, &source)?;
        let mut heading = "";
        let mut first = 0;
        let mut lines = vec![];
        for (i, line) in raw.lines().chain([""]).enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                if !lines.is_empty() {
                    let body = lines.join(" ");
                    let path = format!("{source} {heading}");
                    if let Some(score) = rank(q, &body, &path)
                        && score != 0
                    {
                        out.push(Passage {
                            source: source.clone(),
                            line: first,
                            heading: heading.into(),
                            excerpt: body.chars().take(420).collect(),
                            rank: score,
                        });
                    }
                    lines.clear();
                }
                if line.starts_with('#') {
                    heading = line.trim_start_matches('#').trim();
                }
            }
            if !line.is_empty() {
                if lines.is_empty() {
                    first = i + 1;
                }
                lines.push(line);
            }
        }
    }
    out.sort_by_key(|p| std::cmp::Reverse(p.rank));
    Ok(out)
}
