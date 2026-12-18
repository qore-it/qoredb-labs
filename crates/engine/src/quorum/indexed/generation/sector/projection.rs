//! A lossless resident view, constructed only from a fully rechecked generation.
use super::*;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub enum Request {
    Version(VersionId),
    Point {
        key: u8,
        through: u64,
        select: Select,
    },
}

pub struct Answer {
    pub document: Option<Document>,
    pub data: [u64; 5],
    pub routes: u64,
}

pub struct Lookup {
    path: PathKind,
    pub alignment: Option<Alignment>,
}

enum PathKind {
    Full(Reader),
    Folded {
        tape: Box<[u8]>,
        packs: Vec<live::Holder>,
        index: live::Holder,
    },
}

fn count(bytes: &[u8], i: usize) -> u8 {
    (bytes[i / 2] >> (4 * (i % 2))) & 15
}

fn pattern(rows: &[Row], period: usize) -> Option<(Vec<u8>, Vec<i32>)> {
    let mut times = vec![];
    let mut keys = vec![];
    for (group, chunk) in rows.chunks_exact(period).enumerate() {
        let mut time = None;
        let mut i = 0;
        for (slot, (input, decision)) in chunk.iter().enumerate() {
            let (t, d) = &rows[slot];
            if t.writes.len() != input.writes.len()
                || (d.verdict == Verdict::Committed) != (decision.verdict == Verdict::Committed)
            {
                return None;
            }
            if decision.verdict != Verdict::Committed {
                continue;
            }
            for w in &input.writes {
                let at = i32::try_from(w.time).ok()?;
                if *time.get_or_insert(at) != at {
                    return None;
                }
                if group == 0 {
                    keys.push(w.key);
                } else if keys.get(i) != Some(&w.key) {
                    return None;
                }
                i += 1;
            }
        }
        times.push(time?);
    }
    Some((keys, times))
}

fn compress(root: &[u8], rows: &[Row]) -> Option<Box<[u8]>> {
    for period in (2..=rows.len() / 2).step_by(2) {
        if !rows.len().is_multiple_of(period) {
            continue;
        }
        let Some((keys, times)) = pattern(rows, period) else {
            continue;
        };
        let min = *times.iter().min()?;
        let width = 32 - times.iter().max()?.abs_diff(min).leading_zeros() as usize;
        let mut out = root[..HEAD].to_vec();
        out.extend((period as u16).to_le_bytes());
        out.extend(min.to_le_bytes());
        out.push(width as u8);
        out.extend(&root[INDEX..INDEX + period / 2]);
        out.extend(keys);
        let start = out.len();
        out.resize(start + (width * times.len()).div_ceil(8), 0);
        if out.len() >= root.len() {
            continue;
        }
        for (i, t) in times.iter().enumerate() {
            let delta = t.abs_diff(min);
            for shift in 0..width {
                let bit = i * width + shift;
                out[start + bit / 8] |= (((delta >> shift) & 1) as u8) << (bit % 8);
            }
        }
        return Some(out.into_boxed_slice());
    }
    None
}

struct Projection<'a> {
    head: &'a [u8],
    slots: usize,
    period: usize,
    min: i32,
    width: usize,
    counts: &'a [u8],
    keys: &'a [u8],
    times: &'a [u8],
    stride: usize,
}

impl<'a> Projection<'a> {
    // Only the private output of compress can reach this decoder.
    fn view(tape: &'a [u8]) -> Self {
        let (head, tail) = tape.split_at(HEAD);
        let slots = u16::from_le_bytes([head[33], head[34]]) as usize;
        let period = u16::from_le_bytes([tail[0], tail[1]]) as usize;
        let min = i32::from_le_bytes(tail[2..6].try_into().expect("time base"));
        let width = tail[6] as usize;
        let (counts, rest) = tail[7..].split_at(period / 2);
        let mut stride = 0;
        let mut eligible = 0;
        for i in 0..period {
            let entry = count(counts, i);
            stride += usize::from(entry & 7);
            if entry >= 8 {
                eligible += usize::from(entry & 7);
            }
        }
        let (keys, times) = rest.split_at(eligible);
        Self {
            head,
            slots,
            period,
            min,
            width,
            counts,
            keys,
            times,
            stride,
        }
    }

    fn time(&self, group: usize) -> i64 {
        let mut delta = 0i64;
        for shift in 0..self.width {
            let bit = group * self.width + shift;
            delta |= i64::from((self.times[bit / 8] >> (bit % 8)) & 1) << shift;
        }
        i64::from(self.min) + delta
    }

    fn last(&self, key: u8, limit: usize) -> Option<(usize, usize)> {
        let mut i = 0;
        let mut hit = None;
        for pos in 0..limit {
            let cell = count(self.counts, pos);
            if cell < 8 {
                continue;
            }
            for ordinal in 0..usize::from(cell & 7) {
                if self.keys[i] == key {
                    hit = Some((pos, ordinal));
                }
                i += 1;
            }
        }
        hit
    }

    fn choose(&self, request: Request) -> Result<Option<(usize, usize)>> {
        let (key, through, select) = match request {
            Request::Point {
                key,
                through,
                select,
            } => (key, through, select),
            Request::Version(id) => {
                if id.transaction == 0 || id.transaction > self.slots as u64 {
                    return Err(Failure::Stale);
                }
                return Ok(Some((id.transaction as usize - 1, id.ordinal as usize)));
            }
        };
        if through > self.slots as u64 || !matches!(select, Select::Latest | Select::Effective(_)) {
            return Err(Failure::Invalid);
        }
        let Some(full) = self.last(key, self.period) else {
            return Ok(None);
        };
        let mut best = None;
        for group in 0..(through as usize).div_ceil(self.period) {
            let at = group * self.period;
            let n = through as usize - at;
            let (local, j) = if n >= self.period {
                full
            } else if let Some(hit) = self.last(key, n) {
                hit
            } else {
                continue;
            };
            let time = self.time(group);
            let rank = match select {
                Select::Latest => 0,
                Select::Effective(t) if time <= t => time,
                _ => continue,
            };
            let candidate = (rank, at + local, j);
            best = Some(best.map_or(candidate, |old| candidate.max(old)));
        }
        Ok(best.map(|(_, i, j)| (i, j)))
    }

    fn get(
        &self,
        packs: &[live::Holder],
        request: Request,
        access: Access,
        bill: &mut Audit,
    ) -> Result<Option<Document>> {
        let Some((pos, j)) = self.choose(request)? else {
            return Ok(None);
        };
        let local = pos % self.period;
        let status = count(self.counts, local);
        if status < 8 || j >= usize::from(status & 7) {
            return Err(Failure::Stale);
        }
        let before = (0..local)
            .map(|i| usize::from(count(self.counts, i) & 7))
            .sum::<usize>();
        let sector = pos / self.period * self.stride + before + j;
        let k = self.head[32] as usize;
        let page = sector / PER_PAGE;
        let location = (page % k, page / k * PAGE + sector % PER_PAGE * N);
        let (bytes, _) = read::read_slot(packs, k, location, access, bill)?;
        verify(self.head, &label(pos + 1, j), &bytes)?;
        let d = decode(pos + 1, j, &bytes)?;
        require(d.time == self.time(pos / self.period))?;
        if let Request::Point { key, .. } = request {
            require(d.key == key)?;
        }
        Ok(Some(d))
    }
}

impl Choice<'_> {
    pub fn lookup(&self, dir: &Path, missing: u8) -> Result<Lookup> {
        let (reader, source) = self.open(dir, missing)?;
        Lookup::build(reader, &source)
    }
}

impl Lookup {
    fn build(reader: Reader, source: &[u8]) -> Result<Self> {
        require(sum(source) == reader.root[41..HEAD])?;
        let rows: Vec<Row> = serde_json::from_slice(source).map_err(|_| Failure::Corrupt)?;
        let tape = compress(&reader.root, &rows);
        let alignment = reader.alignment();
        reader.check()?;
        let path = match tape {
            Some(tape) => PathKind::Folded {
                tape,
                packs: reader.packs,
                index: reader.index,
            },
            None => PathKind::Full(reader),
        };
        Ok(Self { path, alignment })
    }

    pub fn folded(&self) -> bool {
        matches!(self.path, PathKind::Folded { .. })
    }

    /// Data-dependent resident bytes only. Never load an externally supplied tape.
    pub fn description(&self) -> &[u8] {
        match &self.path {
            PathKind::Full(r) => &r.root,
            PathKind::Folded { tape, .. } => tape,
        }
    }

    pub fn query(&self, request: Request, access: Access) -> Result<Answer> {
        let (document, bill) = match &self.path {
            PathKind::Full(reader) => {
                let mut round = reader.start(access)?;
                let document = match request {
                    Request::Version(id) => Some(round.version(id)?),
                    Request::Point {
                        key,
                        through,
                        select,
                    } => round.point(key, through, select)?,
                };
                (document, round.bill)
            }
            PathKind::Folded { tape, packs, index } => {
                let check = || {
                    index.check()?;
                    packs.iter().try_for_each(live::Holder::check)
                };
                check()?;
                let mut bill = Audit::default();
                let doc = Projection::view(tape).get(packs, request, access, &mut bill)?;
                check()?;
                (doc, bill)
            }
        };
        Ok(Answer {
            document,
            data: bill.data,
            routes: bill.routes,
        })
    }
}
