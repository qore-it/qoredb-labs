//! Two owner-written journals: source pins in Labs, release facts in production.
use crate::{
    GoalError,
    canonical::{is_sha256, sha256_hex},
    model::validate_token,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub mod coordination;
mod journal;
mod production;
pub use production::{Action, Event, Release, State};

type Result<T> = std::result::Result<T, GoalError>;
const SOURCES: &str = "qoredb-labs/source-registry/v1";
const HISTORY: &str = "qoredb/production-history/v1";
pub const EMPTY: &str = "empty";

fn check(ok: bool, why: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(GoalError::Invalid(why.into()))
    }
}

fn digest(s: &str) -> bool {
    is_sha256(s) && s.bytes().any(|b| b != b'0')
}

fn revision(s: &str) -> Result<()> {
    check(
        s.len() == 40
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && s.bytes().any(|b| b != b'0'),
        "expected a nonzero full lowercase commit ID",
    )
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub revision: String,
    pub version: String,
    pub tree_sha256: String,
    pub lock_sha256: String,
    pub manifest_sha256: String,
    pub verification_sha256: String,
    pub files: u64,
}

impl Source {
    pub fn validate_version(version: &str) -> Result<()> {
        let mut parts = version.split('.');
        check(
            (0..3).all(|_| {
                parts
                    .next()
                    .is_some_and(|s| s.parse::<u64>().is_ok_and(|n| n.to_string() == s))
            }) && parts.next().is_none(),
            "invalid source version",
        )
    }

    pub fn validate(&self) -> Result<()> {
        revision(&self.revision)?;
        Self::validate_version(&self.version)?;
        check(
            (5..=200_000).contains(&self.files),
            "invalid source inventory size",
        )?;
        let mut pins = BTreeSet::new();
        for pin in [
            &self.tree_sha256,
            &self.manifest_sha256,
            &self.lock_sha256,
            &self.verification_sha256,
        ] {
            check(
                digest(pin) && pins.insert(pin),
                "invalid or reused source digest",
            )?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    pub name: String,
    pub source: Source,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record<T> {
    schema: String,
    sequence: u64,
    previous_sha256: Option<String>,
    item: T,
}

#[derive(Serialize)]
pub struct Entry<T> {
    pub sequence: u64,
    pub sha256: String,
    pub item: T,
}

fn encode<T: Serialize>(record: &Record<T>) -> Result<Vec<u8>> {
    let mut raw = serde_json::to_vec_pretty(record)?;
    raw.push(b'\n');
    Ok(raw)
}

fn chain<T: Serialize + DeserializeOwned>(rows: &[Vec<u8>], schema: &str) -> Result<Vec<Entry<T>>> {
    let mut history = Vec::with_capacity(rows.len());
    let mut prior = None;
    for (i, raw) in rows.iter().enumerate() {
        let r: Record<T> = serde_json::from_slice(raw)?;
        let sequence = i as u64 + 1;
        check(
            r.schema == schema && r.sequence == sequence && r.previous_sha256 == prior,
            "registry schema, sequence or predecessor mismatch",
        )?;
        check(encode(&r)? == *raw, "noncanonical registry entry")?;
        let sha256 = sha256_hex(raw);
        prior = Some(sha256.clone());
        history.push(Entry {
            sequence,
            sha256,
            item: r.item,
        });
    }
    Ok(history)
}

fn next<T: Serialize>(schema: &str, rows: &[Vec<u8>], item: T) -> Result<Vec<u8>> {
    encode(&Record {
        schema: schema.into(),
        sequence: rows.len() as u64 + 1,
        previous_sha256: rows.last().map(|b| sha256_hex(b)),
        item,
    })
}

fn validate_sources(rows: &[Vec<u8>], extra: Option<&Proposal>) -> Result<Vec<Entry<Proposal>>> {
    let entries = chain::<Proposal>(rows, SOURCES)?;
    let mut names = BTreeSet::new();
    let mut commits = BTreeSet::new();
    for p in entries.iter().map(|e| &e.item).chain(extra) {
        validate_token("source name", &p.name)?;
        p.source.validate()?;
        check(
            names.insert(p.name.to_ascii_lowercase()) && commits.insert(&p.source.revision),
            "source name or revision already registered",
        )?;
    }
    Ok(entries)
}

/// The CLI constructs the proposal from a local VCS revision before calling this.
pub fn register(registry: &Path, head: &str, proposal: Proposal) -> Result<String> {
    journal::append(registry, head, |rows| {
        validate_sources(rows, Some(&proposal))?;
        next(SOURCES, rows, proposal)
    })
}

pub fn lookup(registry: &Path, pin: &str) -> Result<Proposal> {
    check(digest(pin), "invalid source pin")?;
    validate_sources(&journal::read(registry)?, None)?
        .into_iter()
        .find(|entry| entry.sha256 == pin)
        .map(|entry| entry.item)
        .ok_or_else(|| GoalError::NotFound("unknown source pin".into()))
}

fn apply_history(
    rows: &[Vec<u8>],
    sources: &[Entry<Proposal>],
    extra: Option<&Event>,
) -> Result<(State, Vec<Entry<Event>>)> {
    let entries = chain::<Event>(rows, HISTORY)?;
    let indexed: BTreeMap<_, _> = sources
        .iter()
        .map(|s| (s.sha256.as_str(), s.item.name.as_str()))
        .collect();
    let mut evidence = BTreeSet::new();
    let mut state = State::default();
    for event in entries.iter().map(|e| &e.item).chain(extra) {
        let name = indexed.get(event.source_sha256.as_str()).ok_or_else(|| {
            GoalError::Invalid(
                "production references unknown source; refresh the Labs registry".into(),
            )
        })?;
        check(
            evidence.insert(&event.evidence_sha256),
            "production evidence already recorded",
        )?;
        state.apply(event, name)?;
    }
    Ok((state, entries))
}

/// A production output must never become an extra member of the source registry.
pub fn check_output(registry: &Path, output: &Path) -> Result<()> {
    let root = registry.canonicalize()?;
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = output
        .file_name()
        .ok_or_else(|| GoalError::Invalid("expected a production directory name".into()))?;
    let destination = parent.canonicalize()?.join(name);
    check(
        !destination.starts_with(&root) && !root.starts_with(&destination),
        "source registry and production output must be disjoint",
    )
}

/// Only a production-owned history changes. Its entries never confer authority on Labs.
pub fn record(registry: &Path, history: &Path, head: &str, event: Event) -> Result<String> {
    let sources = validate_sources(&journal::read(registry)?, None)?;
    check_output(registry, history)?;
    journal::append(history, head, |rows| {
        apply_history(rows, &sources, Some(&event))?;
        next(HISTORY, rows, event)
    })
}

#[derive(Serialize)]
pub struct Feed<T> {
    pub head: String,
    pub total: usize,
    pub entries: Vec<Entry<T>>,
}

fn feed<T>(mut entries: Vec<Entry<T>>, since: Option<&str>) -> Result<Feed<T>> {
    let head = entries
        .last()
        .map_or_else(|| EMPTY.into(), |e| e.sha256.clone());
    let total = entries.len();
    if let Some(anchor) = since
        && anchor != EMPTY
    {
        let i = entries
            .iter()
            .position(|e| e.sha256 == anchor)
            .ok_or_else(|| {
                GoalError::Invalid(
                    "pinned history is not a prefix; check for truncation or divergence".into(),
                )
            })?;
        entries.drain(..=i);
    }
    Ok(Feed {
        head,
        total,
        entries,
    })
}

#[derive(Serialize)]
pub struct Snapshot {
    pub sources: Feed<Proposal>,
    pub events: Option<Feed<Event>>,
    pub production: Option<State>,
}

pub fn inspect(
    registry: &Path,
    history: Option<&Path>,
    since: Option<&str>,
    since_event: Option<&str>,
) -> Result<Snapshot> {
    let sources = validate_sources(&journal::read(registry)?, None)?;
    let (production, events) = if let Some(path) = history {
        let (state, entries) = apply_history(&journal::read(path)?, &sources, None)?;
        (Some(state), Some(feed(entries, since_event)?))
    } else {
        check(since_event.is_none(), "--since-event requires --history")?;
        (None, None)
    };
    Ok(Snapshot {
        sources: feed(sources, since)?,
        events,
        production,
    })
}
