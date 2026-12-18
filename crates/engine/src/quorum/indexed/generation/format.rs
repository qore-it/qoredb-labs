use super::*;

const VERDICTS: [Verdict; 4] = [
    Verdict::Committed,
    Verdict::ReadOnly,
    Verdict::Conflict,
    Verdict::Exists,
];

#[derive(Default)]
pub(super) struct Streams {
    pub meta: Vec<u8>,
    pub values: Vec<u8>,
}

impl Streams {
    pub fn push(&mut self, t: &tx::Input, d: Decision, prior: &mut Prev) -> Result<()> {
        self.meta.extend(t.id.to_le_bytes());
        Self::base(&mut self.meta, &t.base.cut)?;
        Self::controls(&mut self.meta, t, d)?;
        for (j, w) in t.writes.iter().enumerate() {
            let prev = if d.verdict == Verdict::Committed {
                prior.insert(
                    w.key,
                    VersionId {
                        transaction: d.receipt.sequence,
                        ordinal: j as u16,
                    },
                )
            } else {
                None
            };
            self.meta.extend([w.key]);
            self.meta.extend(w.time.to_le_bytes());
            self.meta
                .extend(prev.map_or(0, |id| id.transaction).to_le_bytes());
            self.meta
                .extend(prev.map_or(0, |id| id.ordinal).to_le_bytes());
            let Edit::Put(text) = &w.edit else {
                return Err(Failure::Invalid);
            };
            require(text.len() == SIZE)?;
            self.values.extend(text.as_bytes());
        }
        Ok(())
    }

    pub(super) fn base(m: &mut Vec<u8>, cut: &Pin) -> Result<()> {
        m.extend(cut.through.to_le_bytes());
        let s = &cut.commitment;
        require(s.len() == 64 && s.is_ascii())?;
        for i in (0..64).step_by(2) {
            m.push(u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| Failure::Invalid)?);
        }
        Ok(())
    }

    pub(super) fn controls(m: &mut Vec<u8>, t: &tx::Input, d: Decision) -> Result<()> {
        let verdict = VERDICTS
            .iter()
            .position(|v| *v == d.verdict)
            .ok_or(Failure::Invalid)?;
        m.extend([
            verdict as u8 + 1,
            t.reads.len() as u8,
            t.spans.len() as u8,
            t.unique.len() as u8,
            t.writes.len() as u8,
        ]);
        for w in &t.reads {
            m.push(w.key);
            match w.select {
                Select::Latest => m.push(0),
                Select::Effective(a) => {
                    m.push(1);
                    m.extend(a.to_le_bytes());
                }
                _ => return Err(Failure::Invalid),
            }
            m.push(u8::from(w.seen.is_some()));
            if let Some((id, time)) = w.seen {
                m.extend(id.transaction.to_le_bytes());
                m.extend(id.ordinal.to_le_bytes());
                m.extend(time.to_le_bytes());
            }
        }
        for &(a, b) in &t.spans {
            m.extend([a, b]);
        }
        m.extend(&t.unique);
        Ok(())
    }

    pub fn join(self, layout: Layout) -> Vec<u8> {
        let mut prefix = vec![0; layout.pages(self.values.len() / SIZE) * PAGE];
        for (i, raw) in self.values.as_chunks::<SIZE>().0.iter().enumerate() {
            let start = layout.start(i);
            prefix[start..start + SIZE].copy_from_slice(raw);
        }
        let mut meta = self.meta.as_slice();
        if layout == Layout::Slack {
            for page in prefix.as_chunks_mut::<PAGE>().0 {
                let (piece, rest) = meta.split_at(meta.len().min(TAIL));
                page[PAGE - TAIL..PAGE - TAIL + piece.len()].copy_from_slice(piece);
                meta = rest;
            }
        }
        prefix.extend_from_slice(meta);
        prefix.resize(prefix.len().next_multiple_of(PAGE), 0);
        prefix
    }
}

pub(super) struct Route {
    pub slot: u64,
    pub ordinal: u16,
    pub key: u8,
    pub time: i64,
    pub previous: Option<VersionId>,
    pub first: usize,
    pub width: usize,
}

pub(super) struct Cursor<'a>(pub(super) &'a [u8]);

impl Cursor<'_> {
    pub(super) fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (piece, rest) = self.0.split_at_checked(N).ok_or(Failure::Corrupt)?;
        self.0 = rest;
        piece.try_into().map_err(|_| Failure::Corrupt)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take::<1>()?[0])
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take()?))
    }
    fn time(&mut self) -> Result<i64> {
        Ok(i64::from_le_bytes(self.take()?))
    }
    fn version(&mut self) -> Result<VersionId> {
        Ok(VersionId {
            transaction: self.u64()?,
            ordinal: u16::from_le_bytes(self.take()?),
        })
    }
    pub(super) fn observation(&mut self) -> Result<tx::Witness> {
        let key = self.u8()?;
        let select = match self.u8()? {
            0 => Select::Latest,
            1 => Select::Effective(self.time()?),
            _ => return Err(Failure::Corrupt),
        };
        let seen = match self.u8()? {
            0 => None,
            1 => Some((self.version()?, self.time()?)),
            _ => return Err(Failure::Corrupt),
        };
        Ok(tx::Witness { key, select, seen })
    }
}

pub(super) fn restore(seal: &Seal, raw: &[u8]) -> Result<(Vec<u8>, Vec<Route>)> {
    use std::fmt::Write as _;
    let page_bytes = seal.layout.pages(seal.writes) * PAGE;
    let (data, spill) = raw.split_at_checked(page_bytes).ok_or(Failure::Corrupt)?;
    let mut meta = Vec::new();
    if seal.layout == Layout::Slack {
        for page in data.as_chunks::<PAGE>().0 {
            meta.extend_from_slice(&page[PAGE - TAIL..]);
        }
    }
    meta.extend_from_slice(spill);
    require(meta.len() >= seal.meta && meta[seal.meta..].iter().all(|&b| b == 0))?;
    let mut cursor = Cursor(&meta[..seal.meta]);
    let mut rows = Vec::with_capacity(seal.positions);
    let mut routes = vec![];
    let mut next = 0;
    let mut latest = Prev::new();
    let mut ids = BTreeSet::new();
    for position in seal.first..seal.first + seal.positions {
        let id = cursor.u64()?;
        require(ids.insert(id))?;
        let through = cursor.u64()?;
        require(through <= position as u64)?;
        let mut commitment = String::with_capacity(64);
        for b in cursor.take::<32>()? {
            write!(commitment, "{b:02x}").expect("string");
        }
        let cut = Pin {
            domain: seal.domain,
            epoch: 1,
            group: through,
            through,
            checkpoint: through + 2,
            commitment,
        };
        let base = branches::View {
            cut,
            branch: 0,
            policy: 0,
        };
        let [code, nr, ns, nu, nw] = cursor.take()?;
        let verdict = *VERDICTS
            .get(usize::from(code).wrapping_sub(1))
            .ok_or(Failure::Corrupt)?;
        let mut t = tx::Input {
            actor: 0,
            id,
            base,
            reads: vec![],
            spans: vec![],
            unique: vec![],
            writes: vec![],
        };
        for _ in 0..nr {
            t.reads.push(cursor.observation()?);
        }
        for _ in 0..ns {
            t.spans.push((cursor.u8()?, cursor.u8()?));
        }
        for _ in 0..nu {
            t.unique.push(cursor.u8()?);
        }
        let slot = position as u64 + 1;
        let committed = verdict == Verdict::Committed;
        require(!committed || nw > 0)?;
        require(verdict != Verdict::ReadOnly || nw == 0)?;
        let first = next;
        for j in 0..nw {
            let key = cursor.u8()?;
            let time = cursor.time()?;
            let v = cursor.version()?;
            let previous = (v.transaction != 0).then_some(v);
            require(
                v.transaction < slot && v.ordinal < 4 && (v.transaction != 0 || v.ordinal == 0),
            )?;
            let ordinal = u16::from(j);
            if committed {
                let last = latest.insert(
                    key,
                    VersionId {
                        transaction: slot,
                        ordinal,
                    },
                );
                require(last == previous || last.is_none() && v.transaction <= seal.first as u64)?;
                routes.push(Route {
                    slot,
                    ordinal,
                    key,
                    time,
                    previous,
                    first,
                    width: nw.into(),
                });
            } else {
                require(previous.is_none())?;
            }
            let at = seal.layout.start(next);
            let text = std::str::from_utf8(data.get(at..at + SIZE).ok_or(Failure::Corrupt)?)
                .map_err(|_| Failure::Corrupt)?;
            t.writes.push(Write {
                key,
                time,
                edit: Edit::Put(text.into()),
            });
            next += 1;
        }
        t.check()?;
        let receipt = Receipt {
            store_id: seal.domain,
            sequence: slot,
            events: if committed { nw.into() } else { 0 },
        };
        rows.push((t, Decision { receipt, verdict }));
    }
    let bytes = canonical(&rows)?;
    require(next == seal.writes && cursor.0.is_empty() && sum(&bytes) == seal.rows)?;
    Ok((bytes, routes))
}
