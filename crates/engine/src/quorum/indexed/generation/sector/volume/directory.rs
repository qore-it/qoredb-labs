use super::*;

const PERIOD: usize = 24;
const GROUPS: usize = SLOTS / PERIOD;
const PREFIX: usize = 12;
const CAP: usize = 340;
pub(super) type Hit = (i64, usize, usize, i64);

pub(super) fn append(
    out: &mut Vec<u8>,
    p: &Part<'_>,
    rows: &[Row],
    patches: bool,
    dictionary: bool,
) -> Result<()> {
    let counts = &p.root[INDEX..INDEX + SLOTS / 2];
    let repeated = counts
        .chunks(PERIOD / 2)
        .all(|v| v == &counts[..PERIOD / 2]);
    let start = out.len();
    out.extend([0; 2]);
    out.extend((p.start as u32).to_le_bytes());
    out.extend((p.keys as u32).to_le_bytes());
    out.extend([u8::from(repeated), 0]);
    out.extend(&p.root[..INDEX]);
    out.extend(if repeated {
        &counts[..PERIOD / 2]
    } else {
        counts
    });
    if repeated
        && patches
        && let Some(data) = exceptions(rows)
        && out.len() - start + data.len() <= CAP
    {
        out[start + 11] = 1;
        out.extend(data);
    } else if repeated
        && dictionary
        && let Some(data) = columns::encode(rows)
        && out.len() - start + data.len() <= 1024
    {
        out[start + 11] = 2;
        out.extend(data);
    }
    let n = u16::try_from(out.len() - start).map_err(|_| Failure::Limit)?;
    out[start..start + 2].copy_from_slice(&n.to_le_bytes());
    Ok(())
}

fn exceptions(rows: &[Row]) -> Option<Vec<u8>> {
    let mut template = vec![];
    let mut times = vec![];
    let mut edits = vec![];
    let mut rank = 0u16;
    for (i, period) in rows.as_chunks::<PERIOD>().0.iter().enumerate() {
        let mut base = None;
        let visible = period
            .iter()
            .filter(|(_, d)| d.verdict == Verdict::Committed)
            .flat_map(|(t, _)| &t.writes);
        for (j, w) in visible.enumerate() {
            let time = u8::try_from(w.time).ok()?;
            let main = *base.get_or_insert(time);
            if i == 0 {
                template.push(w.key);
            }
            if template[j] != w.key || main != time {
                edits.extend(rank.to_le_bytes());
                edits.extend([w.key, time]);
                if edits.len() > CAP {
                    return None;
                }
            }
            rank += 1;
        }
        times.push(base?);
    }
    template.extend(times);
    template.extend(edits);
    Some(template)
}

pub(super) struct Map<'a> {
    data: &'a [u8],
    counts: &'a [u8],
    exceptions: &'a [u8],
}

pub(super) fn at(mut data: &[u8], i: usize) -> Map<'_> {
    for _ in 0..i {
        data = &data[u16::from_le_bytes([data[0], data[1]]) as usize..];
    }
    let data = &data[..u16::from_le_bytes([data[0], data[1]]) as usize];
    let n = if data[10] == 1 { PERIOD / 2 } else { SLOTS / 2 };
    let (counts, exceptions) = data[PREFIX + INDEX..].split_at(n);
    Map {
        data,
        counts,
        exceptions,
    }
}

impl Map<'_> {
    pub(super) fn head(&self) -> &[u8] {
        &self.data[PREFIX..PREFIX + HEAD]
    }

    fn offset(&self, i: usize) -> usize {
        u32::from_le_bytes(self.data[i..i + 4].try_into().expect("verified offset")) as usize
    }

    fn cell(&self, i: usize) -> usize {
        usize::from((self.counts[i / 2 % self.counts.len()] >> (4 * (i % 2))) & 15)
    }

    pub(super) fn location(&self, pos: usize, j: usize) -> Result<(usize, usize)> {
        require(pos < SLOTS && self.cell(pos) >= 8 && j < self.cell(pos) % 8)?;
        let span = self.counts.len() * 2;
        let prefix = |len: usize| (0..len).map(|i| self.cell(i) % 8).sum::<usize>();
        let rank = (pos / span) * prefix(span) + prefix(pos % span) + j;
        Ok((
            rank / 8 % K,
            self.offset(2) + rank / (8 * K) * PAGE + rank % 8 * N,
        ))
    }

    fn patched(
        &self,
        key: u8,
        first: usize,
        limit: usize,
        mut consider: impl FnMut(usize, usize, i64),
    ) {
        let n = (0..PERIOD)
            .map(|i| self.cell(i).saturating_sub(8))
            .sum::<usize>();
        let (pattern, tail) = self.exceptions.split_at(n);
        let (times, edits) = tail.split_at(GROUPS);
        let mut changes = edits.as_chunks::<4>().0.iter().peekable();
        let mut ordinal = 0;
        for pos in 0..limit.min(SLOTS) {
            for j in 0..self.cell(pos).saturating_sub(8) {
                let mut k = pattern[ordinal % n];
                let mut time = times[pos / PERIOD];
                if let Some(&e) = changes.peek()
                    && u16::from_le_bytes([e[0], e[1]]) as usize == ordinal
                {
                    (k, time) = (e[2], e[3]);
                    changes.next();
                }
                if k == key {
                    consider(first + pos + 1, j, time.into());
                }
                ordinal += 1;
            }
        }
    }

    pub(super) fn find(
        &self,
        index: &Holder,
        first: usize,
        query: (u8, usize, Select),
        access: Access,
        bill: &mut Audit,
    ) -> Result<Option<Hit>> {
        let (key, cut, select) = query;
        let bitmap = &self.data[PREFIX + HEAD..PREFIX + INDEX];
        let byte = key as usize / 8;
        let bit = 1 << (key % 8);
        if bitmap[byte] & bit == 0 {
            return Ok(None);
        }
        let mut best = None;
        let mut consider = |slot: usize, j: usize, time: i64| {
            if slot > cut || matches!(select,Select::Effective(t) if time>t) {
                return;
            }
            let rank = if select == Select::Latest { 0 } else { time };
            let hit = (rank, slot, j, time);
            best = Some(best.map_or(hit, |old| hit.max(old)));
        };
        if self.data[11] == 2 {
            let widths = std::array::from_fn::<_, PERIOD, _>(|i| self.cell(i).saturating_sub(8));
            columns::select(self.exceptions, key, first, cut, &widths, consider);
        } else if self.data[11] == 1 {
            self.patched(key, first, cut - first, consider);
        } else {
            let i = bitmap[..byte].iter().map(|b| b.count_ones()).sum::<u32>()
                + (bitmap[byte] & (bit - 1)).count_ones();
            let sector = index.read(self.offset(6) + N * i as usize, access)?;
            bill.routes += 1;
            verify(self.head(), &[b'r', key], &sector)?;
            let count = sector[0] as usize;
            require(
                (1..=MAX_KEYS_PER_ROUTE).contains(&count)
                    && sector[1 + count * 7..480].iter().all(|&v| v == 0),
            )?;
            let mut cursor = Cursor(&sector[1..]);
            for _ in 0..count {
                let slot = u16::from_le_bytes(cursor.take()?) as usize;
                let [j] = cursor.take()?;
                let time = i32::from_le_bytes(cursor.take()?);
                require(slot > first && slot <= first + SLOTS)?;
                consider(slot, j as usize, time.into());
            }
        }
        Ok(best)
    }
}
