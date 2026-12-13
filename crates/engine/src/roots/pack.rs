use super::*;
use std::collections::BTreeSet;
use std::io::Write;
use std::os::unix::fs::FileExt;
use std::thread;

const MAX_SPAN: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Segment {
    pub data: Span,
    pub index: Option<Span>,
    pub tip: String,
    pub erased: Option<(u8, u8)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Manifest {
    pub domain: String,
    pub layout: Layout,
    pub width: u8,
    pub segments: Vec<Segment>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Footprint {
    pub body_bytes: u64,
    pub index_bytes: u64,
    pub useful_bytes: u64,
    pub build_us: u64,
    pub stage_us: u64,
    pub owner_us: [u64; 3],
}

pub struct Prepared {
    pub(super) manifest: Manifest,
    pub(super) cost: Footprint,
}

impl Prepared {
    pub fn cost(&self) -> Footprint {
        self.cost
    }
    pub fn identity(&self) -> Result<String> {
        tag(&self.manifest)
    }
    pub fn description(&self) -> Result<String> {
        String::from_utf8(encode(&self.manifest)?).map_err(|_| Failure::Corrupt)
    }
}

#[derive(Default)]
struct Builder {
    cursor: u8,
    prior: String,
    erased: Option<(u8, u8)>,
    ids: BTreeSet<u32>,
    touched: BTreeSet<u8>,
}

impl Builder {
    fn append(&mut self, idx: &mut Index, request: &Intent, body: Span) -> Result<()> {
        if request.id == 0
            || !self.ids.insert(request.id)
            || request.puts.len() > 4
            || (request.erase.is_some() && (!request.puts.is_empty() || request.gap.is_some()))
            || (request.erase.is_none() && request.puts.is_empty() && request.gap.is_none())
        {
            return Err(Failure::Invalid);
        }
        let mut unique = BTreeSet::new();
        for p in &request.puts {
            if !unique.insert(p.key) || p.value.is_empty() || p.value.len() > 4096 {
                return Err(Failure::Invalid);
            }
        }
        let mut conflict = false;
        if let Some(g) = request.gap {
            if g.end <= g.start || g.checked_to != g.end {
                return Err(Failure::Coverage);
            }
            conflict = self.touched.range(g.start..g.end).next().is_some();
        }
        self.cursor += 1;
        let slot = self.cursor;
        let verdict = if self.erased.is_some() {
            Verdict::Policy
        } else if conflict {
            Verdict::Conflict
        } else if request.puts.is_empty() && request.erase.is_none() {
            Verdict::ReadOnly
        } else {
            Verdict::Commit
        };
        let mut events = 0;
        let mut erase = None;
        if verdict == Verdict::Commit {
            erase = request.erase;
            if let Some(key) = erase {
                self.erased = Some((slot, key));
            }
            for put in &request.puts {
                self.touched.insert(put.key);
                idx.keys.entry(put.key).or_default().push(Version {
                    slot,
                    ordinal: events,
                    time: put.time,
                });
                let mut terms = BTreeMap::<&str, u16>::new();
                for token in put.value.split_whitespace() {
                    *terms.entry(token).or_default() += 1;
                }
                for (token, tf) in terms {
                    idx.terms
                        .entry(token.to_owned())
                        .or_default()
                        .push((slot, events, put.key, tf));
                }
                events += 1;
            }
        }
        let receipt = Receipt {
            slot,
            id: request.id,
            verdict,
            events,
        };
        self.prior = tag(&(&self.prior, &body.digest, receipt))?;
        idx.ids.insert(request.id, slot);
        idx.rows.push(Row {
            receipt,
            body,
            commitment: self.prior.clone(),
            erase,
        });
        Ok(())
    }

    fn segment(&mut self, domain: &str, offset: u64, items: &[Intent]) -> Result<(Index, Vec<u8>)> {
        if items.len() != CAP as usize {
            return Err(Failure::Coverage);
        }
        let mut bytes = Vec::new();
        let mut idx = Index::default();
        for r in items {
            if r.domain != domain {
                return Err(Failure::Stale);
            }
            let start = bytes.len();
            bytes.extend(encode(r)?);
            self.append(
                &mut idx,
                r,
                Span::new(offset + start as u64, &bytes[start..])?,
            )?;
            bytes.push(b'\n');
        }
        Ok((idx, bytes))
    }
}

impl Span {
    fn new(offset: u64, bytes: &[u8]) -> Result<Self> {
        let len = bytes.len() as u64;
        if len == 0 || len > MAX_SPAN {
            return Err(Failure::Limit);
        }
        Ok(Self {
            offset,
            len,
            digest: hash(bytes),
        })
    }
    fn load(&self, file: &File) -> Result<Vec<u8>> {
        if self.len == 0
            || self.len > MAX_SPAN
            || self
                .offset
                .checked_add(self.len)
                .is_none_or(|end| end > 8 * MAX_SPAN)
        {
            return Err(Failure::Coverage);
        }
        let mut buf = vec![0; self.len as usize];
        file.read_exact_at(&mut buf, self.offset)?;
        if hash(&buf) != self.digest {
            return Err(Failure::Corrupt);
        }
        Ok(buf)
    }
}

pub(super) fn path(base: &Path, id: usize) -> PathBuf {
    base.join(format!("owner-{id}.pack"))
}

fn store(base: &Path, id: usize, bytes: &[u8]) -> Result<u64> {
    let start = Instant::now();
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path(base, id))?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(us(start))
}

pub(super) fn copies<T: Send>(op: impl Fn(usize) -> Result<T> + Sync) -> Result<[T; 3]> {
    thread::scope(|s| {
        let f = &op;
        let jobs = [0, 1, 2].map(|i| s.spawn(move || f(i)));
        let mut out = vec![];
        for job in jobs {
            out.push(job.join().map_err(|_| Failure::Unknown)??);
        }
        out.try_into().map_err(|_| Failure::Unknown)
    })
}

pub(super) fn prepare(
    base: &Path,
    domain: &str,
    layout: Layout,
    commands: &[Intent],
) -> Result<Prepared> {
    let start = Instant::now();
    if !matches!(commands.len(), 8 | 32) {
        return Err(Failure::Limit);
    }
    let mut bytes = Vec::new();
    let mut builder = Builder {
        prior: domain.to_owned(),
        ..Builder::default()
    };
    let mut manifest = Manifest {
        domain: domain.to_owned(),
        layout,
        width: commands.len() as u8,
        segments: vec![],
    };
    let mut useful = 0;
    let mut bodies = 0;
    for chunk in commands.chunks(CAP as usize) {
        let (idx, raw) = builder.segment(domain, bytes.len() as u64, chunk)?;
        for (row, item) in idx.rows.iter().zip(chunk) {
            if row.receipt.verdict == Verdict::Commit {
                useful += item.puts.iter().map(|p| p.value.len() as u64).sum::<u64>();
            }
        }
        bodies += raw.len() as u64;
        let data = Span::new(bytes.len() as u64, &raw)?;
        bytes.extend(raw);
        let index = if layout == Layout::Tail && builder.cursor == manifest.width {
            None
        } else {
            let raw = encode(&idx)?;
            let span = Span::new(bytes.len() as u64, &raw)?;
            bytes.extend(raw);
            Some(span)
        };
        manifest.segments.push(Segment {
            data,
            index,
            tip: builder.prior.clone(),
            erased: builder.erased,
        });
    }
    let build_us = us(start);
    let start = Instant::now();
    let owner_us = copies(|i| store(base, i, &bytes))?;
    File::open(base)?.sync_all()?;
    Ok(Prepared {
        manifest,
        cost: Footprint {
            body_bytes: bodies,
            index_bytes: bytes.len() as u64 - bodies,
            useful_bytes: useful,
            build_us,
            stage_us: us(start),
            owner_us,
        },
    })
}

impl Manifest {
    pub(super) fn check(&self) -> Result<()> {
        if !matches!(self.width, 8 | 32) || self.segments.len() != usize::from(self.width / CAP) {
            return Err(Failure::Corrupt);
        }
        let mut end = 0;
        for (i, segment) in self.segments.iter().enumerate() {
            let indexed = self.layout == Layout::Full || i + 1 < self.segments.len();
            if segment.index.is_some() != indexed {
                return Err(Failure::Coverage);
            }
            for span in std::iter::once(&segment.data).chain(segment.index.iter()) {
                if span.offset != end || span.len == 0 || span.len > MAX_SPAN {
                    return Err(Failure::Corrupt);
                }
                end += span.len;
            }
        }
        Ok(())
    }

    pub(super) fn indexed(&self) -> u8 {
        self.width - if self.layout == Layout::Tail { CAP } else { 0 }
    }

    pub(super) fn tip(&self, through: u8) -> Result<&str> {
        if through == 0 {
            return Ok(&self.domain);
        }
        if !through.is_multiple_of(CAP) {
            return Err(Failure::Invalid);
        }
        self.segments
            .get(usize::from(through / CAP - 1))
            .map(|s| s.tip.as_str())
            .ok_or(Failure::Coverage)
    }

    // Derive the covering index from the durable commands before any endorsement.
    pub(super) fn verify(&self, file: &File) -> Result<u64> {
        self.check()?;
        let mut builder = Builder {
            prior: self.domain.clone(),
            ..Builder::default()
        };
        let mut read = 0;
        for segment in &self.segments {
            let expected = segment.rebuild(&self.domain, file, &mut builder)?;
            read += segment.data.len;
            if let Some(span) = &segment.index {
                if encode(&expected)? != span.load(file)? {
                    return Err(Failure::Coverage);
                }
                read += span.len;
            }
        }
        Ok(read)
    }
}

impl Segment {
    fn rebuild(&self, domain: &str, file: &File, builder: &mut Builder) -> Result<Index> {
        let raw = self.data.load(file)?;
        let data = raw.strip_suffix(b"\n").ok_or(Failure::Corrupt)?;
        let commands = data
            .split(|&b| b == b'\n')
            .map(decode)
            .collect::<Result<Vec<Intent>>>()?;
        let (index, checked) = builder.segment(domain, self.data.offset, &commands)?;
        if checked != raw || builder.prior != self.tip || builder.erased != self.erased {
            return Err(Failure::Corrupt);
        }
        Ok(index)
    }
}

impl Reader {
    fn install(file: &File, m: &Manifest, through: u8) -> Result<(Vec<Index>, Reads)> {
        let mut indexes: Vec<Index> = vec![];
        let mut work = Reads::default();
        for (i, s) in m
            .segments
            .iter()
            .take(usize::from(through / CAP))
            .enumerate()
        {
            let next = if let Some(span) = &s.index {
                work.indexes += 1;
                work.index_bytes += span.len;
                decode(&span.load(file)?)?
            } else {
                let cursor = i as u8 * CAP;
                let mut builder = Builder {
                    cursor,
                    prior: m.tip(cursor)?.to_owned(),
                    erased: i.checked_sub(1).and_then(|j| m.segments[j].erased),
                    ids: indexes
                        .iter()
                        .flat_map(|idx| idx.ids.keys().copied())
                        .collect(),
                    touched: indexes
                        .iter()
                        .flat_map(|idx| idx.keys.keys().copied())
                        .collect(),
                };
                work.replayed += CAP;
                work.replay_bytes += s.data.len;
                s.rebuild(&m.domain, file, &mut builder)?
            };
            if next.rows.len() != CAP as usize
                || next.rows.last().is_none_or(|r| r.commitment != s.tip)
            {
                return Err(Failure::Coverage);
            }
            indexes.push(next);
        }
        Ok((indexes, work))
    }

    pub(super) fn activate(
        base: &Path,
        m: &Manifest,
        through: u8,
        lease: std::sync::Arc<File>,
    ) -> Result<Self> {
        m.check()?;
        m.tip(through)?;
        if through == 0 {
            return Err(Failure::Invalid);
        }
        let mut files = vec![];
        for i in 0..3 {
            match File::open(path(base, i)) {
                Ok(f) => files.push(f),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(Failure::Unavailable),
            }
        }
        if files.len() < 2 {
            return Err(Failure::Unavailable);
        }
        let mut applied = thread::scope(|scope| {
            let jobs: Vec<_> = files
                .iter()
                .map(|f| scope.spawn(move || Self::install(f, m, through)))
                .collect();
            jobs.into_iter()
                .map(|j| j.join().map_err(|_| Failure::Unknown)?)
                .collect::<Result<Vec<_>>>()
        })?;
        let (indexes, mut reads) = applied.pop().ok_or(Failure::Unavailable)?;
        for (other, cost) in applied {
            if other != indexes || cost.replayed != reads.replayed {
                return Err(Failure::Corrupt);
            }
            reads.index_bytes += cost.index_bytes;
            reads.replay_bytes += cost.replay_bytes;
            reads.indexes += cost.indexes;
        }
        let policy = m.segments[usize::from(through / CAP - 1)].erased;
        Ok(Self {
            _lease: lease,
            domain: m.domain.clone(),
            through,
            policy: policy.map_or(0, |x| x.0),
            erased: policy.map(|x| x.1),
            files,
            indexes,
            reads,
        })
    }

    pub(super) fn body(&mut self, n: u8) -> Result<Intent> {
        let row = self.row(n)?.clone();
        for file in &self.files {
            self.reads.bodies += 1;
            self.reads.body_bytes += row.body.len;
            if let Ok(raw) = row.body.load(file) {
                let intent: Intent = decode(&raw)?;
                if intent.domain != self.domain || intent.id != row.receipt.id {
                    return Err(Failure::Corrupt);
                }
                return Ok(intent);
            }
        }
        Err(Failure::Unavailable)
    }
}
