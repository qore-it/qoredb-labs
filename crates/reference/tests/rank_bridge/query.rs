use qoredb::{Cut, SearchHit, SearchScore, SearchSelector, Selector, VersionId};
use std::cmp::Ordering;
use std::collections::BTreeMap;

use super::cursor;
use super::format::*;
use super::inventory::PartPin;
use super::part::Part;

#[derive(Clone, Debug)]
pub struct QueryOptions {
    pub selector: SearchSelector,
    pub rows: usize,
    pub examined: u64,
    pub after: Option<String>,
}

impl Default for QueryOptions {
    fn default() -> Self {
        Self {
            selector: SearchSelector::One(Selector::Latest),
            rows: 20,
            examined: 100_000,
            after: None,
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct BridgePage {
    pub cut: Cut,
    pub selector: String,
    pub terms: Vec<String>,
    pub documents: u64,
    pub tokens: u64,
    pub total_hits: usize,
    pub items: Vec<SearchHit>,
    pub next: Option<String>,
    pub examined: u64,
    pub decoded_bytes: u64,
    pub work: Stats,
}

pub struct Composite {
    prefix: Part,
    suffix: Part,
    open_bytes: u64,
    open_files: u64,
    open_probes: u64,
    resident_bytes: u64,
    manifest_entries: u64,
}

impl Composite {
    pub fn open(prefix_pin: &PartPin, suffix_pin: &PartPin) -> Result<Self> {
        let prefix = Part::open(prefix_pin)?;
        let suffix = Part::open(suffix_pin)?;
        if prefix.meta().start != 1 {
            return Err(Refusal::NonGenesisPrefix {
                start: prefix.meta().start,
            });
        }
        if prefix.meta().store_id != suffix.meta().store_id
            || prefix.meta().through.checked_add(1) != Some(suffix.meta().start)
        {
            return Err(Refusal::WrongBoundary {
                prefix_through: prefix.meta().through,
                suffix_start: suffix.meta().start,
            });
        }
        let open_bytes = prefix.open_bytes() + suffix.open_bytes();
        let open_files = prefix.open_files() + suffix.open_files();
        let open_probes = prefix.open_probes() + suffix.open_probes();
        let resident_bytes = prefix.resident_bytes() + suffix.resident_bytes();
        let manifest_entries = prefix.inventory_entries() + suffix.inventory_entries();
        Ok(Self {
            prefix,
            suffix,
            open_bytes,
            open_files,
            open_probes,
            resident_bytes,
            manifest_entries,
        })
    }

    pub fn prefix(&self) -> &Part {
        &self.prefix
    }

    pub fn suffix(&self) -> &Part {
        &self.suffix
    }

    pub fn open_bytes(&self) -> u64 {
        self.open_bytes
    }

    pub fn open_files(&self) -> u64 {
        self.open_files
    }

    pub fn open_probes(&self) -> u64 {
        self.open_probes
    }

    pub fn resident_bytes(&self) -> u64 {
        self.resident_bytes
    }

    pub fn manifest_entries(&self) -> u64 {
        self.manifest_entries
    }

    pub fn query(&self, cut: Cut, text: &str, options: &QueryOptions) -> Result<BridgePage> {
        let mut stats = Stats::default();
        self.query_inner(cut, text, options, &mut stats)
    }

    pub fn query_measured(
        &self,
        cut: Cut,
        text: &str,
        options: &QueryOptions,
    ) -> (Result<BridgePage>, Stats) {
        let mut stats = Stats::default();
        let result = self.query_inner(cut, text, options, &mut stats);
        (result, stats)
    }

    fn query_inner(
        &self,
        cut: Cut,
        text: &str,
        options: &QueryOptions,
        stats: &mut Stats,
    ) -> Result<BridgePage> {
        if !(1..=256).contains(&options.rows) || !(1..=1_000_000).contains(&options.examined) {
            return Err(Refusal::Invalid("invalid search budget"));
        }
        if cut.store_id.to_string() != self.prefix.meta().store_id {
            return Err(Refusal::WrongStore);
        }
        if cut.sequence > self.suffix.meta().through {
            return Err(Refusal::StaleSuffix {
                requested: cut.sequence,
                covered: self.suffix.meta().through,
            });
        }
        let terms = query_terms(text)?;
        let select_all = match options.selector {
            SearchSelector::All => true,
            SearchSelector::One(Selector::Latest) => false,
            _ => return Err(Refusal::Invalid("rank bridge supports latest and all")),
        };
        if cut.sequence == 0 {
            if options.after.is_some() {
                return Err(Refusal::InvalidCursor);
            }
            return Ok(BridgePage {
                cut,
                selector: selector_label(options.selector),
                terms,
                documents: 0,
                tokens: 0,
                total_hits: 0,
                items: Vec::new(),
                next: None,
                examined: 0,
                decoded_bytes: 0,
                work: Stats::default(),
            });
        }
        let use_suffix = cut.sequence > self.prefix.meta().through;
        let parts: Vec<&Part> = if use_suffix {
            vec![&self.prefix, &self.suffix]
        } else {
            vec![&self.prefix]
        };
        let corpus = if use_suffix {
            let prefix_entry = self.prefix.entry(self.prefix.meta().through)?;
            let suffix_entry = self.suffix.entry(cut.sequence)?;
            if select_all {
                prefix_entry
                    .all
                    .add(suffix_entry.all)
                    .ok_or(Refusal::Gap("corpus total overflow"))?
            } else {
                prefix_entry
                    .latest
                    .add(suffix_entry.latest)
                    .and_then(|total| total.sub(suffix_entry.removed_latest))
                    .ok_or(Refusal::Gap("supersession exceeds prefix corpus"))?
            }
        } else {
            let entry = self.prefix.entry(cut.sequence)?;
            if select_all { entry.all } else { entry.latest }
        };

        let limit = options.examined;
        let candidates = gather_candidates(&parts, cut.sequence, &terms, stats, limit)?;
        let selected = if select_all {
            candidates.into_values().collect()
        } else {
            select_latest(candidates, &parts, cut.sequence, stats, limit)?
        };
        let mut ranked = Vec::with_capacity(selected.len());
        for candidate in selected {
            ranked.push(Ranked {
                score: score(
                    candidate.length,
                    candidate.frequency,
                    corpus.documents,
                    corpus.tokens,
                )?,
                entity: candidate.entity,
                id: candidate.id,
            });
        }
        ranked.sort_unstable_by(Ranked::compare);

        let start = if let Some(after) = &options.after {
            let (sequence, id) = cursor::parts(after)?;
            if sequence != cut.sequence {
                return Err(Refusal::InvalidCursor);
            }
            let position = ranked
                .iter()
                .position(|row| row.id == id)
                .ok_or(Refusal::InvalidCursor)?;
            let body = cursor::CursorBody {
                cut,
                terms: terms.clone(),
                selector: options.selector,
                id,
                score: ranked[position].score,
            };
            if cursor::token(&body)? != *after {
                return Err(Refusal::InvalidCursor);
            }
            position + 1
        } else {
            0
        };
        let end = ranked.len().min(start.saturating_add(options.rows));
        let mut items = Vec::with_capacity(end.saturating_sub(start));
        for row in &ranked[start..end] {
            let part = if row.id.transaction <= self.prefix.meta().through {
                &self.prefix
            } else {
                &self.suffix
            };
            let version = part.version(row.id, stats, limit)?;
            if version.id != row.id || version.entity != row.entity {
                return Err(Refusal::Gap("ranked identity disagrees with document"));
            }
            items.push(SearchHit {
                version,
                score: row.score,
            });
        }
        let next = if end < ranked.len() {
            let last = &ranked[end - 1];
            let body = cursor::CursorBody {
                cut,
                terms: terms.clone(),
                selector: options.selector,
                id: last.id,
                score: last.score,
            };
            Some(cursor::token(&body)?)
        } else {
            None
        };
        let examined = stats.examined();
        let decoded_bytes = stats.bytes_read;
        Ok(BridgePage {
            cut,
            selector: selector_label(options.selector),
            terms,
            documents: corpus.documents,
            tokens: corpus.tokens,
            total_hits: ranked.len(),
            items,
            next,
            examined,
            decoded_bytes,
            work: stats.clone(),
        })
    }
}

#[derive(Clone, Debug)]
struct Candidate {
    id: VersionId,
    entity: String,
    length: u64,
    frequency: u64,
}

struct Ranked {
    entity: String,
    id: VersionId,
    score: SearchScore,
}

impl Ranked {
    fn compare(&self, other: &Self) -> Ordering {
        let left = u128::from(self.score.numerator) * u128::from(other.score.denominator);
        let right = u128::from(other.score.numerator) * u128::from(self.score.denominator);
        right
            .cmp(&left)
            .then_with(|| self.entity.cmp(&other.entity))
            .then_with(|| id_key(self.id).cmp(&id_key(other.id)))
    }
}

fn gather_candidates(
    parts: &[&Part],
    cut: u64,
    terms: &[String],
    stats: &mut Stats,
    limit: u64,
) -> Result<BTreeMap<(u64, u16), Candidate>> {
    let mut matches: Option<BTreeMap<(u64, u16), Candidate>> = None;
    for term in terms {
        let mut rows = BTreeMap::new();
        for part in parts {
            for row in part.postings(term, cut, stats, limit)? {
                let key = id_key(row.id);
                if rows.insert(key, row).is_some() {
                    return Err(Refusal::Gap("duplicate posting in materialized parts"));
                }
            }
        }
        if let Some(existing) = matches.as_mut() {
            let mut next = BTreeMap::new();
            for (key, row) in rows {
                let Some(candidate) = existing.remove(&key) else {
                    continue;
                };
                if candidate.entity != row.entity || candidate.length != row.length {
                    return Err(Refusal::Gap("posting components disagree"));
                }
                next.insert(
                    key,
                    Candidate {
                        id: candidate.id,
                        entity: candidate.entity,
                        length: candidate.length,
                        frequency: candidate.frequency + row.frequency,
                    },
                );
            }
            *existing = next;
        } else {
            matches = Some(
                rows.into_iter()
                    .map(|(key, row)| {
                        (
                            key,
                            Candidate {
                                id: row.id,
                                entity: row.entity,
                                length: row.length,
                                frequency: row.frequency,
                            },
                        )
                    })
                    .collect(),
            );
        }
    }
    Ok(matches.unwrap_or_default())
}

fn select_latest(
    candidates: BTreeMap<(u64, u16), Candidate>,
    parts: &[&Part],
    cut: u64,
    stats: &mut Stats,
    limit: u64,
) -> Result<Vec<Candidate>> {
    let mut by_entity: BTreeMap<String, Vec<Candidate>> = BTreeMap::new();
    for candidate in candidates.into_values() {
        by_entity
            .entry(candidate.entity.clone())
            .or_default()
            .push(candidate);
    }
    let mut selected = Vec::new();
    for (entity, list) in by_entity {
        let mut latest: Option<VersionId> = None;
        for part in parts {
            if let Some(id) = part.latest_id(&entity, cut, stats, limit)?
                && latest.is_none_or(|old| id_key(id) > id_key(old))
            {
                latest = Some(id);
            }
        }
        if let Some(id) = latest
            && let Some(candidate) = list.into_iter().find(|candidate| candidate.id == id)
        {
            selected.push(candidate);
        }
    }
    Ok(selected)
}

pub fn naive_merge_lists(
    composite: &Composite,
    cut: Cut,
    text: &str,
    selector: SearchSelector,
) -> Result<Vec<SearchHit>> {
    if !matches!(selector, SearchSelector::One(Selector::Latest)) {
        return Err(Refusal::Invalid("naive list merge supports latest only"));
    }
    let terms = query_terms(text)?;
    let mut stats = Stats::default();
    let prefix_cut = cut.sequence.min(composite.prefix().meta().through);
    let mut hits = local_query(
        composite.prefix(),
        prefix_cut,
        &terms,
        selector,
        &mut stats,
        u64::MAX,
    )?;
    if cut.sequence > composite.prefix().meta().through {
        hits.extend(local_query(
            composite.suffix(),
            cut.sequence,
            &terms,
            selector,
            &mut stats,
            u64::MAX,
        )?);
    }
    hits.sort_by(compare_hit_order);
    Ok(hits)
}

fn local_query(
    part: &Part,
    cut: u64,
    terms: &[String],
    selector: SearchSelector,
    stats: &mut Stats,
    limit: u64,
) -> Result<Vec<SearchHit>> {
    let parts = [part];
    let candidates = gather_candidates(&parts, cut, terms, stats, limit)?;
    let selected = if matches!(selector, SearchSelector::All) {
        candidates.into_values().collect()
    } else {
        select_latest(candidates, &parts, cut, stats, limit)?
    };
    let entry = part.entry(cut)?;
    let corpus = if matches!(selector, SearchSelector::All) {
        entry.all
    } else {
        entry.latest
    };
    let mut ranked = Vec::with_capacity(selected.len());
    for candidate in selected {
        ranked.push(Ranked {
            score: score(
                candidate.length,
                candidate.frequency,
                corpus.documents,
                corpus.tokens,
            )?,
            entity: candidate.entity,
            id: candidate.id,
        });
    }
    ranked.sort_unstable_by(Ranked::compare);
    let mut hits = Vec::with_capacity(ranked.len());
    for row in ranked {
        let version = part.version(row.id, stats, limit)?;
        if version.id != row.id || version.entity != row.entity {
            return Err(Refusal::Gap("local rank identity disagrees with document"));
        }
        hits.push(SearchHit {
            version,
            score: row.score,
        });
    }
    Ok(hits)
}
