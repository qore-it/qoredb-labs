use super::*;

mod history;

const MAX_VISITS: usize = 512;

impl Anchor {
    fn includes(&self, view: &View, branch: u32, position: u64) -> bool {
        if branch == view.branch {
            position <= view.cut.through
        } else {
            self.ancestors
                .get(&branch)
                .is_some_and(|cut| position <= cut.through)
        }
    }
}

impl Policy {
    fn redact(&self, doc: &mut Document) {
        if self.erased.contains(&doc.key) {
            doc.edit = Edit::Erased
        } else if self.denied.contains(&doc.key) {
            doc.edit = Edit::Denied
        }
    }
}

struct Candidate {
    key: u8,
    id: VersionId,
    freq: u64,
    length: u64,
    score: Option<Score>,
}

#[derive(Default)]
struct Corpus {
    n: u64,
    length: u64,
    hits: Vec<Candidate>,
}

impl Corpus {
    fn add(&mut self, key: u8, id: VersionId, length: u64, freq: u64) {
        self.hits.push(Candidate {
            key,
            id,
            freq,
            length,
            score: None,
        })
    }

    fn inspect(&mut self, doc: &Document, q: &Query, terms: &BTreeSet<String>) {
        if q.text.is_none() {
            if doc.edit.text().is_some() || matches!(q.select, Select::All | Select::Exact(_)) {
                self.add(doc.key, doc.id, 0, 0);
            }
            return;
        }
        let Some(body) = doc.edit.text() else { return };
        let tokens = block::tokenize(body);
        let length = tokens.len() as u64;
        self.n += 1;
        self.length += length;
        let mut found = BTreeSet::new();
        let mut frequency = 0;
        for token in &tokens {
            if terms.contains(token) {
                found.insert(token);
                frequency += 1;
            }
        }
        if found.len() == terms.len() {
            self.add(doc.key, doc.id, length, frequency)
        }
    }

    fn rank(mut self, q: &Query) -> Vec<Candidate> {
        self.hits.retain(|hit| (q.start..q.end).contains(&hit.key));
        if q.text.is_some() {
            for hit in &mut self.hits {
                let numerator = 4 * hit.freq * self.length;
                hit.score = Some(Score {
                    numerator,
                    denominator: numerator + self.length + 3 * hit.length * self.n,
                });
            }
        }
        self.hits.sort_by(|a, b| {
            let order = match (&a.score, &b.score) {
                (Some(x), Some(y)) => (u128::from(y.numerator) * u128::from(x.denominator))
                    .cmp(&(u128::from(x.numerator) * u128::from(y.denominator))),
                _ => std::cmp::Ordering::Equal,
            };
            order.then_with(|| {
                (a.key, a.id.transaction, a.id.ordinal).cmp(&(
                    b.key,
                    b.id.transaction,
                    b.id.ordinal,
                ))
            })
        });
        self.hits
    }
}

#[cfg(feature = "quorum")]
pub(crate) fn rank_candidates(
    q: &Query,
    terms: &[String],
    docs: Vec<Document>,
    n: u64,
    length: u64,
) -> Result<Vec<Hit>> {
    let wanted = terms.iter().cloned().collect();
    let mut corpus = Corpus::default();
    let mut by_key = BTreeMap::new();
    for doc in docs {
        corpus.inspect(&doc, q, &wanted);
        if by_key.insert(doc.key, doc).is_some() {
            return Err(Error::Gap);
        }
    }
    if corpus.n > n || corpus.length > length {
        return Err(Error::Gap);
    }
    corpus.n = n;
    corpus.length = length;
    corpus
        .rank(q)
        .into_iter()
        .map(|h| {
            Ok(Hit {
                doc: by_key.remove(&h.key).ok_or(Error::Gap)?,
                score: h.score,
            })
        })
        .collect()
}

type Cache = BTreeMap<u64, Event>;

struct Reader<'a, T> {
    db: &'a mut BranchStore<T>,
    view: &'a View,
    anchor: Anchor,
    cache: Cache,
}

impl<'a, T: Transport> Reader<'a, T> {
    fn new(db: &'a mut BranchStore<T>, actor: u32, view: &'a View) -> Result<(Self, Directory)> {
        let anchor = db.authorize(actor, view)?;
        let dir = db.directory(view, &anchor)?;
        Ok((
            Self {
                db,
                view,
                anchor,
                cache: Cache::new(),
            },
            dir,
        ))
    }

    fn load(&mut self, key: u8, id: VersionId) -> Result<Document> {
        let pos = id.transaction;
        if pos == 0 || pos > self.view.cut.through {
            return Err(Error::Gap);
        }
        if !self.cache.contains_key(&pos) {
            if self.cache.len() >= MAX_VISITS {
                return Err(Error::Limit);
            }
            let event = self.db.event(pos)?;
            if !self.anchor.includes(self.view, event.marker.branch, pos) {
                return Err(Error::Gap);
            }
            self.cache.insert(pos, event);
        }
        let mut doc = self.cache[&pos]
            .documents
            .get(usize::from(id.ordinal))
            .filter(|v| v.key == key && v.id == id)
            .cloned()
            .ok_or(Error::Gap)?;
        if doc.previous.is_some_and(|prev| prev.transaction >= pos) {
            return Err(Error::Gap);
        }
        self.db.policy.redact(&mut doc);
        Ok(doc)
    }

    fn temporal(&mut self, key: u8, at: Option<i64>) -> Result<Option<Document>> {
        let mut selected: Option<Document> = None;
        for (branch, checkpoint, through) in self.bounds() {
            let mut cut = self.view.cut.clone();
            cut.checkpoint = checkpoint;
            let selector = at.map_or(Selector::Oldest, Selector::EventTime);
            let Some(id) =
                self.db
                    .publisher
                    .at::<VersionId>(&cut, &version_key(branch, key), selector)?
            else {
                continue;
            };
            if id.transaction > through {
                return Err(Error::Gap);
            }
            let doc = self.load(key, id)?;
            if self.cache[&id.transaction].marker.branch != branch
                || at.is_some_and(|t| doc.time > t)
            {
                return Err(Error::Gap);
            }
            if selected.as_ref().is_none_or(|old| match at {
                None => id.transaction < old.id.transaction,
                Some(_) => (doc.time, id.transaction) > (old.time, old.id.transaction),
            }) {
                selected = Some(doc);
            }
        }
        Ok(selected)
    }

    fn select(&mut self, key: u8, head: VersionId, mode: Select) -> Result<Vec<Document>> {
        if let Select::Effective(t) = mode {
            return Ok(self.temporal(key, Some(t))?.into_iter().collect());
        }
        if mode == Select::Oldest {
            return Ok(vec![self.temporal(key, None)?.ok_or(Error::Gap)?]);
        }
        if let Select::Exact(id) = mode {
            return self.exact(key, id, head);
        }
        let mut cursor = Some(head);
        let mut out = vec![];
        while let Some(id) = cursor {
            let doc = self.load(key, id)?;
            cursor = doc.previous;
            match mode {
                Select::Latest => return Ok(vec![doc]),
                Select::All => out.push(doc),
                _ => unreachable!(),
            }
        }
        Ok(out)
    }
}

fn offset(cursor: Option<&Cursor>, binding: &str, limit: usize) -> Result<u64> {
    if !(1..=64).contains(&limit) {
        return Err(Error::Limit);
    }
    match cursor {
        None => Ok(0),
        Some(c) if c.binding == digest(&encode(&(binding, c.offset, c.key))?) => Ok(c.offset),
        _ => Err(Error::Stale),
    }
}

fn continuation(binding: &str, offset: u64, key: Option<u8>) -> Result<Cursor> {
    Ok(Cursor {
        binding: digest(&encode(&(binding, offset, key))?),
        offset,
        key,
    })
}

impl<T: Transport> BranchStore<T> {
    #[cfg(feature = "quorum")]
    pub(crate) fn authorize_indexed(&mut self, actor: u32, view: &View) -> Result<()> {
        self.authorize(actor, view)?;
        if actor != 0
            || view.branch != 0
            || view.policy != 0
            || !self.policy.erased.is_empty()
            || !self.policy.denied.is_empty()
        {
            return Err(Error::Stale);
        }
        Ok(())
    }

    pub fn point(&mut self, actor: u32, view: &View, key: u8, select: Select) -> Result<Point> {
        if key == MARKER || select == Select::All {
            return Err(Error::Invalid);
        }
        let (mut r, dir) = Reader::new(self, actor, view)?;
        let layers = r.db.layers(dir.get(&(key / 8)))?;
        let document = match layers.get(key) {
            None => None,
            Some(meta) => r.select(key, meta.id, select)?.pop(),
        };
        Ok(Point {
            view: view.clone(),
            key,
            select,
            document,
        })
    }

    pub fn page(
        &mut self,
        actor: u32,
        view: &View,
        q: &Query,
        cursor: Option<&Cursor>,
        limit: usize,
    ) -> Result<Page<Hit>> {
        if q.start >= q.end || q.text.as_ref().is_some_and(|s| s.len() > 4096) {
            return Err(Error::Invalid);
        }
        let terms: BTreeSet<_> = q
            .text
            .as_deref()
            .map(block::tokenize)
            .unwrap_or_default()
            .into_iter()
            .collect();
        if q.text.is_some() && terms.is_empty() {
            return Err(Error::Invalid);
        }
        let binding = digest(&encode(&("page", actor, view, q))?);
        let after = offset(cursor, &binding, limit)?;
        let (mut r, dir) = Reader::new(self, actor, view)?;
        if q.select == Select::All && q.text.is_none() {
            let key = cursor.and_then(|c| c.key).unwrap_or(q.start);
            return r.history(dir, q, &binding, (key, after), limit);
        }
        let begin = usize::try_from(after).map_err(|_| Error::Invalid)?;
        let hidden =
            r.db.policy
                .denied
                .union(&r.db.policy.erased)
                .copied()
                .collect::<BTreeSet<_>>();
        let mut corpus = Corpus::default();
        let indexed = q.select == Select::Latest && q.text.is_some();
        for link in dir.values() {
            let layers = r.db.layers(Some(link))?;
            if indexed && layers.has_postings() {
                let (n, l, found) = layers.matching(&terms, &hidden);
                corpus.n += n;
                corpus.length += l;
                for (key, meta, freq) in found {
                    let length = meta.length.ok_or(Error::Gap)?;
                    corpus.add(key, meta.id, u64::from(length), u64::from(freq));
                }
            } else {
                for (key, meta) in layers.entries() {
                    if hidden.contains(&key) {
                        continue;
                    }
                    for doc in r.select(key, meta.id, q.select)? {
                        corpus.inspect(&doc, q, &terms);
                    }
                }
            }
        }
        r.db.work.candidates += corpus.hits.len() as u64;
        let ranked = corpus.rank(q);
        if begin > ranked.len() {
            return Err(Error::Invalid);
        }
        let end = (begin + limit).min(ranked.len());
        let mut items = vec![];
        for entry in &ranked[begin..end] {
            let doc = r.load(entry.key, entry.id)?;
            items.push(Hit {
                doc,
                score: entry.score.clone(),
            });
        }
        if indexed && view.cut == r.db.publisher.pin() {
            for &tile in dir.keys() {
                let heat = r.db.heat.entry((view.branch, tile)).or_default();
                *heat = heat.saturating_add(1);
            }
        }
        let next = if end < ranked.len() {
            Some(continuation(&binding, end as u64, None)?)
        } else {
            None
        };
        Ok(Page {
            view: view.clone(),
            query: Some(q.clone()),
            items,
            next,
        })
    }

    /// Budget complete groups examined. A filtered empty page can have a continuation.
    pub fn feed(
        &mut self,
        actor: u32,
        view: &View,
        cursor: Option<&Cursor>,
        limit: usize,
    ) -> Result<Page<Delivery>> {
        let anchor = self.authorize(actor, view)?;
        let binding = digest(&encode(&("feed", actor, view))?);
        let after = offset(cursor, &binding, limit)?;
        if after > view.cut.through {
            return Err(Error::Invalid);
        }
        let end = after.saturating_add(limit as u64).min(view.cut.through);
        let mut items = vec![];
        for i in after..end {
            let position = i + 1;
            let event = self.event(position)?;
            let branch = event.marker.branch;
            if !matches!(event.marker.kind, Kind::Update)
                || !anchor.includes(view, branch, position)
            {
                continue;
            }
            let mut changes = event.documents;
            for doc in &mut changes {
                self.policy.redact(doc)
            }
            items.push(Delivery {
                position,
                branch,
                request: event.request,
                changes,
            });
        }
        let next = if end < view.cut.through {
            Some(continuation(&binding, end, None)?)
        } else {
            None
        };
        Ok(Page {
            view: view.clone(),
            query: None,
            items,
            next,
        })
    }

    /// Resume a drained subscription from its last verified cut on the same branch.
    pub fn follow(
        &mut self,
        actor: u32,
        previous: &View,
        next: &View,
        limit: usize,
    ) -> Result<Page<Delivery>> {
        self.authorize(actor, previous)?;
        if previous.branch != next.branch || previous.cut.checkpoint > next.cut.checkpoint {
            return Err(Error::Stale);
        }
        let binding = digest(&encode(&("feed", actor, next))?);
        let cursor = continuation(&binding, previous.cut.through, None)?;
        self.feed(actor, next, Some(&cursor), limit)
    }
}
