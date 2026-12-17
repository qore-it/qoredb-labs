use super::layout::Route;
use super::*;

#[derive(Clone, Copy, Debug, Default, Serialize, Eq, PartialEq)]
pub struct DomainIo {
    pub reads: u64,
    pub read_bytes: u64,
    pub checks: u64,
    pub rejected: u64,
    pub missing: u64,
    pub bad_length: u64,
    pub slot_bytes: [u64; SLOTS],
}

impl DomainIo {
    pub fn since(self, old: Self) -> Self {
        Self {
            reads: self.reads.saturating_sub(old.reads),
            read_bytes: self.read_bytes.saturating_sub(old.read_bytes),
            checks: self.checks.saturating_sub(old.checks),
            rejected: self.rejected.saturating_sub(old.rejected),
            missing: self.missing.saturating_sub(old.missing),
            bad_length: self.bad_length.saturating_sub(old.bad_length),
            slot_bytes: std::array::from_fn(|i| {
                self.slot_bytes[i].saturating_sub(old.slot_bytes[i])
            }),
        }
    }

    fn add(&mut self, work: Self) {
        self.reads = self.reads.saturating_add(work.reads);
        self.read_bytes = self.read_bytes.saturating_add(work.read_bytes);
        self.checks = self.checks.saturating_add(work.checks);
        self.rejected = self.rejected.saturating_add(work.rejected);
        self.missing = self.missing.saturating_add(work.missing);
        self.bad_length = self.bad_length.saturating_add(work.bad_length);
        for (before, delta) in self.slot_bytes.iter_mut().zip(work.slot_bytes) {
            *before = before.saturating_add(delta);
        }
    }
}

impl Media {
    pub(in crate::tier) fn read(
        &self,
        tier: &Tier,
        loc: Locator,
        span: Range<usize>,
        digest: &[u8],
        proof: Option<ProofUse>,
    ) -> Result<Vec<u8>> {
        tier.check_binding()?;
        let selected;
        let (unit, route) = if let Some(directory) = &self.directory {
            selected = directory.select(loc)?;
            (&selected, &selected.routes[0])
        } else {
            self.index.route(loc)?
        };
        let mut work = DomainIo::default();
        let result = self.fetch(unit, route, span, digest, &mut work);
        self.counters
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .add(work);
        let bytes = result?;
        let mut counters = tier.0.files.reads.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(proof) = proof {
            counters.frame(proof, bytes.len() as u64);
        } else {
            counters.whole_reads = counters.whole_reads.saturating_add(1);
            counters.whole_bytes = counters.whole_bytes.saturating_add(bytes.len() as u64);
        }
        Ok(bytes)
    }

    fn fetch(
        &self,
        unit: &Unit,
        route: &Route,
        span: Range<usize>,
        digest: &[u8],
        work: &mut DomainIo,
    ) -> Result<Vec<u8>> {
        let n = self.index.layout.groups;
        let k = n - 2;
        let symbols = span.start / k..span.end.div_ceil(k);
        let mut pieces = Vec::with_capacity(n);
        for role in 0..n {
            let slot = route.slots[role];
            let Some(member) = &self.slots[slot] else {
                work.missing += 1;
                continue;
            };
            let start = route.offsets[role] + symbols.start;
            let span_bytes = start..start + symbols.len();
            let (id, piece) = if let Some(cells) = &self.cells {
                (None, cells.slice(unit, slot, span_bytes, true)?)
            } else {
                member.domain_slice(unit, slot, span_bytes)?
            };
            let Some(piece) = piece else {
                if id.is_some() {
                    work.bad_length += 1;
                } else {
                    work.missing += 1;
                }
                continue;
            };
            work.reads += 1;
            work.read_bytes += piece.len() as u64;
            work.slot_bytes[slot] += piece.len() as u64;
            pieces.push((role, piece));
            if pieces.len() < k {
                continue;
            }
            // Only bases containing the newly read piece are new.
            let last = 1usize << (pieces.len() - 1);
            for mask in last..2 * last {
                if mask.count_ones() as usize != k {
                    continue;
                }
                let basis: Vec<_> = pieces
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| mask & (1 << i) != 0)
                    .map(|(_, (role, data))| (*role, data.as_slice()))
                    .collect();
                work.checks += 1;
                if let Some(bytes) = codec::decode(k, &basis, span.clone(), route.loc.len, digest) {
                    return Ok(bytes);
                }
                work.rejected += 1;
            }
        }
        Err(Error::Corrupt("no authenticated surviving domain basis"))
    }
}

impl Tier {
    pub(super) fn domain_slice(
        &self,
        unit: &Unit,
        slot: usize,
        span: Range<usize>,
    ) -> Result<(Option<Identity>, Option<Vec<u8>>)> {
        self.check_binding()?;
        let _guard = self
            .0
            .files
            .replacement
            .read()
            .map_err(|_| Error::NeedsRecovery)?;
        let Some((file, meta)) = self.regular(&unit.name)? else {
            return Ok((None, None));
        };
        let id = stamp(&meta);
        if meta.len() != unit.lengths[slot] as u64 {
            return Ok((Some(id), None));
        }
        if span.is_empty() || span.end > unit.lengths[slot] {
            return Err(Error::Corrupt("domain span outside slot file"));
        }
        let mut piece = vec![0; span.len()];
        file.read_exact_at(&mut piece, span.start as u64)
            .storage()?;
        if identity(&file)? != id {
            return Err(Error::Corrupt("domain file changed during read"));
        }
        Ok((Some(id), Some(piece)))
    }
}
