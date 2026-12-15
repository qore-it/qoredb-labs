use super::records::*;
use super::{
    SearchHit, SearchOptions, SearchPage, SearchPath, SearchScore, SearchSelector, cursor,
    cursor_parts, words,
};
use crate::error::StorageResult;
use crate::partition::Frames;
use crate::read::{check_endpoint, history_endpoint};
use crate::schema::{ENTITIES, HISTORY};
use crate::{Cut, Error, Result, Selector, Transaction, Version, VersionId, frame};
use redb::ReadTransaction;
use std::collections::BTreeMap;

const DECODE_LIMIT: usize = 64 * 1024 * 1024;

struct Reader<'a> {
    lineage: Option<&'a crate::branch::Snapshot>,
    frames: Frames,
    sparse: bool,
    cut: Cut,
    cached: Option<Transaction>,
    decoded: usize,
    examined: usize,
    limit: usize,
}

impl Reader<'_> {
    fn load(&mut self, sequence: u64) -> Result<&Transaction> {
        if !self
            .cached
            .as_ref()
            .is_some_and(|tx| tx.sequence == sequence)
        {
            self.cached = Some(if let Some(view) = self.lineage {
                view.load(sequence, &mut self.decoded)?.0
            } else {
                let raw = if self.sparse {
                    self.frames.sparse(sequence)?
                } else {
                    self.frames.get(sequence)?
                };
                let bytes = frame::declared_size(raw.value())?;
                if bytes > DECODE_LIMIT - self.decoded {
                    return Err(Error::Limit("search exceeds decoded byte budget"));
                }
                self.decoded += bytes;
                frame::decode(raw.value(), self.cut.store_id, sequence)?
            });
        }
        Ok(self.cached.as_ref().expect("loaded"))
    }

    fn visit(&mut self, n: usize) -> Result<()> {
        if n > self.limit - self.examined {
            return Err(Error::Limit("search exceeds examined budget"));
        }
        self.examined += n;
        Ok(())
    }

    fn version(&mut self, id: VersionId) -> Result<&Version> {
        self.load(id.transaction)?
            .events
            .get(usize::from(id.ordinal))
            .ok_or(Error::Corrupt("text index references missing version"))
    }
}

#[derive(Clone, Copy)]
struct Match {
    id: VersionId,
    time: Option<i64>,
    length: Option<u32>,
    frequency: u32,
}

impl Match {
    fn measure(version: &Version, terms: &[String]) -> Self {
        let mut seen = 0u32;
        let mut frequency = 0;
        let length = version.operation.payload().map(|body| {
            let mut n = 0;
            for word in words(body) {
                n += 1;
                if let Ok(i) = terms.binary_search(&word) {
                    seen |= 1 << i;
                    frequency += 1;
                }
            }
            n
        });
        if seen != (1 << terms.len()) - 1 {
            frequency = 0;
        }
        Self {
            id: version.id,
            time: version.event_time,
            length,
            frequency,
        }
    }

    fn score(self, corpus: Corpus) -> Result<SearchScore> {
        let length = self
            .length
            .ok_or(Error::Corrupt("deletion in search hits"))?;
        if corpus.documents == 0 || corpus.tokens < u64::from(length) {
            return Err(Error::Corrupt("hit outside ranking corpus"));
        }
        let total = u128::from(corpus.tokens);
        let num = 4 * u128::from(self.frequency) * total;
        let den = num + total + 3 * u128::from(length) * u128::from(corpus.documents);
        let narrow = |n| u64::try_from(n).map_err(|_| Error::Limit("search score overflow"));
        Ok(SearchScore {
            numerator: narrow(num)?,
            denominator: narrow(den)?,
        })
    }
}

#[derive(Default)]
struct Matches {
    corpus: Corpus,
    hits: Vec<(String, Match)>,
}

impl Matches {
    fn include(&mut self, entity: &str, candidate: Match) -> Result<()> {
        if let Some(length) = candidate.length {
            self.corpus.add(length)?;
            if candidate.frequency > 0 {
                self.hits.push((entity.to_owned(), candidate));
            }
        }
        Ok(())
    }
}

// Independent authority scan: neither the version index nor text statistics
// decide the winners. A nonmatching edit still replaces the previous winner.
fn scan(reader: &mut Reader, selector: SearchSelector, terms: &[String]) -> Result<Matches> {
    let mut selected: BTreeMap<String, Match> = BTreeMap::new();
    let mut result = Matches::default();
    if let SearchSelector::One(Selector::Exact(id)) = selector {
        if (1..=reader.cut.sequence).contains(&id.transaction) {
            reader.visit(1)?;
            if let Some(v) = reader
                .load(id.transaction)?
                .events
                .get(usize::from(id.ordinal))
            {
                result.include(&v.entity, Match::measure(v, terms))?;
            }
        }
        return Ok(result);
    }
    for sequence in 1..=reader.cut.sequence {
        let n = reader.load(sequence)?.events.len();
        reader.visit(n)?;
        for v in &reader.load(sequence)?.events {
            let wins = match selector {
                SearchSelector::All => {
                    result.include(&v.entity, Match::measure(v, terms))?;
                    continue;
                }
                SearchSelector::One(Selector::Latest) => true,
                SearchSelector::One(Selector::Oldest) => !selected.contains_key(&v.entity),
                SearchSelector::One(Selector::EventTime(t)) => {
                    v.event_time.is_some_and(|time| time <= t)
                        && selected
                            .get(&v.entity)
                            .is_none_or(|old| old.time <= v.event_time)
                }
                SearchSelector::One(Selector::Exact(_)) => unreachable!(),
            };
            if wins {
                selected.insert(v.entity.clone(), Match::measure(v, terms));
            }
        }
    }
    for (entity, candidate) in selected {
        result.include(&entity, candidate)?;
    }
    Ok(result)
}

fn indexed(
    tx: &ReadTransaction,
    reader: &mut Reader,
    selector: SearchSelector,
    terms: &[String],
) -> Result<Option<Matches>> {
    let cut = reader.cut;
    let id = cut.store_id;
    if matches!(
        selector,
        SearchSelector::One(Selector::EventTime(_) | Selector::Exact(_))
    ) {
        return Ok(None);
    }
    let Some(state) = load(tx, id)? else {
        return Ok(None);
    };
    state.validate(tx)?;
    if state.through < cut.sequence {
        return Ok(None);
    }
    reader.sparse = true;
    let stats = totals_at(&tx.open_table(TOTALS).storage()?, id, cut.sequence)?;
    let corpus = match selector {
        SearchSelector::All => stats.all,
        SearchSelector::One(Selector::Latest) => stats.latest,
        SearchSelector::One(Selector::Oldest) => stats.oldest,
        _ => unreachable!(),
    };
    let buckets = tx.open_table(BUCKETS).storage()?;
    let size = |b: u32| -> Result<u64> {
        match buckets.get(b).storage()? {
            Some(entry) => checked(id, ("bucket", b), entry.value()),
            None => Ok(0),
        }
    };
    let mut rarest = (u64::MAX, OVERFLOW);
    for term in terms {
        let b = bucket(term);
        rarest = rarest.min((size(b)?, b));
    }
    let postings = tx.open_table(POSTINGS).storage()?;
    let docs = tx.open_table(DOCS).storage()?;
    let history = tx.open_table(HISTORY).storage()?;
    let entities = tx.open_table(ENTITIES).storage()?;
    let mut hits = Vec::new();
    for (count, b) in [rarest, (size(OVERFLOW)?, OVERFLOW)] {
        let mut n = 0;
        let mut past_cut = false;
        for row in postings
            .range((b, 0, 0)..=(b, u64::MAX, u16::MAX))
            .storage()?
        {
            let (k, value) = row.storage()?;
            let p = k.value();
            n = increment(n)?;
            if checked(id, ("posting", p), value.value())? != n
                || n > count
                || !(1..=state.through).contains(&p.1)
            {
                return Err(Error::Corrupt("non-consecutive text posting list"));
            }
            if p.1 > cut.sequence {
                past_cut = true;
                break;
            }
            reader.visit(1)?;
            let doc = document(&docs, id, (p.1, p.2))?;
            if doc.tokens.is_none() || doc.next.is_some_and(|s| s > state.through) {
                return Err(Error::Corrupt("invalid indexed text document"));
            }
            if doc.selected(selector, cut.sequence) {
                let v = reader.version(VersionId {
                    transaction: p.1,
                    ordinal: p.2,
                })?;
                let candidate = Match::measure(v, terms);
                if candidate.length != doc.tokens || doc.first != v.predecessor.is_none() {
                    return Err(Error::Corrupt("indexed text disagrees with frame"));
                }
                if candidate.frequency != 0 {
                    if let SearchSelector::One(which) = selector {
                        let endpoint = history_endpoint(
                            &history,
                            &v.entity,
                            cut.sequence,
                            which == Selector::Latest,
                        )?;
                        let head = entities
                            .get(v.entity.as_str())
                            .storage()?
                            .map(|g| g.value());
                        check_endpoint(head, endpoint, cut.sequence, which)?;
                        if endpoint != Some(v.id) {
                            return Err(Error::Corrupt("text hit is not the selected version"));
                        }
                    }
                    hits.push((v.entity.clone(), candidate));
                }
            }
        }
        if !past_cut && n != count {
            return Err(Error::Corrupt("truncated text posting list"));
        }
    }
    Ok(Some(Matches { corpus, hits }))
}

struct Ranked {
    entity: String,
    id: VersionId,
    score: SearchScore,
}

impl Ranked {
    fn compare(&self, other: &Self) -> std::cmp::Ordering {
        let a = u128::from(self.score.numerator) * u128::from(other.score.denominator);
        let b = u128::from(other.score.numerator) * u128::from(self.score.denominator);
        b.cmp(&a)
            .then_with(|| self.entity.cmp(&other.entity))
            .then_with(|| key(self.id).cmp(&key(other.id)))
    }
}

pub(super) fn run(
    tx: &ReadTransaction,
    cut: Cut,
    terms: Vec<String>,
    options: &SearchOptions,
    lineage: Option<&crate::branch::Snapshot>,
    tier: Option<&crate::tier::Tier>,
) -> Result<SearchPage> {
    let mut reader = Reader {
        lineage,
        frames: Frames::open(tx, tier)?,
        sparse: false,
        cut,
        cached: None,
        decoded: 0,
        examined: 0,
        limit: options.examined,
    };
    let selector = options.selector;
    let index = if options.scan || lineage.is_some() {
        None
    } else {
        indexed(tx, &mut reader, selector, &terms)?
    };
    let (path, matches) = match index {
        Some(m) => (SearchPath::Index, m),
        None => (SearchPath::Scan, scan(&mut reader, selector, &terms)?),
    };
    let mut ranked = Vec::with_capacity(matches.hits.len());
    for (entity, hit) in matches.hits {
        ranked.push(Ranked {
            entity,
            id: hit.id,
            score: hit.score(matches.corpus)?,
        });
    }
    ranked.sort_unstable_by(Ranked::compare);
    let start = if let Some(after) = &options.after {
        let (_, id) = cursor_parts(after)?;
        let pos = ranked
            .iter()
            .position(|r| r.id == id)
            .ok_or(Error::Invalid("cursor is not a hit at this cut"))?;
        if cursor(cut, &terms, selector, id, ranked[pos].score)? != *after {
            return Err(Error::Invalid("cursor does not match search"));
        }
        pos + 1
    } else {
        0
    };
    let mut items = Vec::new();
    let mut left = options.bytes;
    for row in ranked.iter().skip(start).take(options.rows) {
        let version = reader.version(row.id)?.clone();
        let hit = SearchHit {
            version,
            score: row.score,
        };
        let bytes = if let Some(view) = lineage {
            frame::canonical_size(&crate::BranchSearchHit {
                version: view.label(hit.version.clone())?,
                score: hit.score,
            })?
        } else {
            frame::canonical_size(&hit)?
        };
        if bytes > left {
            if items.is_empty() {
                return Err(Error::Limit("first hit exceeds page byte budget"));
            }
            break;
        }
        left -= bytes;
        items.push(hit);
    }
    let next = if start + items.len() < ranked.len() {
        let last = items.last().expect("nonempty page");
        Some(cursor(cut, &terms, selector, last.version.id, last.score)?)
    } else {
        None
    };
    Ok(SearchPage {
        cut,
        branch: "main",
        selector: selector.label(),
        terms,
        path,
        documents: matches.corpus.documents,
        tokens: matches.corpus.tokens,
        total_hits: ranked.len(),
        items,
        next,
        examined: reader.examined,
        decoded_bytes: reader.decoded,
    })
}
