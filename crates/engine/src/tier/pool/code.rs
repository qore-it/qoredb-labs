//! The catalog's existing object or selected-frame hash authorizes reconstruction.
use super::*;
pub(crate) mod extent;
mod math;
mod repair;
pub use repair::CodeRepairOptions;

impl Locator {
    pub(crate) fn code_slots(self) -> [usize; 4] {
        std::array::from_fn(|i| {
            let group = (usize::from(self.digest[0]) + i) % 4;
            self.route.map_or_else(
                || 2 * group + usize::from((self.digest[1] >> group) & 1),
                |(mode, b)| mode.slot(b, group),
            )
        })
    }

    pub(crate) fn code_name(self) -> String {
        if let Some(span) = self.extent {
            let mut name = Self {
                digest: span.id,
                ..self
            }
            .name();
            name.replace_range(64.., ".qex");
            return name;
        }
        let mut name = self.name();
        name.replace_range(64.., ".q42");
        name
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub struct TierCodeStatus {
    pub store_id: StoreId,
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub enabled: bool,
    pub available_mask: u8,
    pub shards: u8,
    pub shard_reads: u64,
    pub missing: u64,
    pub invalid_lengths: u64,
    pub pair_checks: u64,
    pub pair_rejections: u64,
    pub verified_reads: u64,
    pub read_bytes: u64,
    pub slot_read_bytes: [u64; 8],
    pub created: u64,
    pub reused: u64,
    pub written_bytes: u64,
    pub readback_bytes: u64,
}

#[derive(Default, Clone, Copy)]
pub(super) struct Counters {
    shard_reads: u64,
    missing: u64,
    invalid_lengths: u64,
    pair_checks: u64,
    pair_rejections: u64,
    verified_reads: u64,
    read_bytes: u64,
    slot_read_bytes: [u64; SLOTS],
    created: u64,
    reused: u64,
    written_bytes: u64,
    readback_bytes: u64,
}

impl Store {
    pub fn tier_code(&self) -> Result<TierCodeStatus> {
        let info = self.tier()?;
        let pool = self
            .tier
            .as_ref()
            .and_then(Tier::pool)
            .filter(|p| p.code.is_some());
        let c = pool.map(|p| *p.code_counts()).unwrap_or_default();
        Ok(TierCodeStatus {
            store_id: info.store_id,
            head: info.head,
            external_through: info.through,
            external_ranges: info.partitions,
            external_bytes: info.file_bytes,
            enabled: pool.is_some(),
            available_mask: self.observe(|| pool.map_or(Ok(0), Pool::available_mask))?,
            shards: if pool.is_some() { 4 } else { 0 },
            shard_reads: c.shard_reads,
            missing: c.missing,
            invalid_lengths: c.invalid_lengths,
            pair_checks: c.pair_checks,
            pair_rejections: c.pair_rejections,
            verified_reads: c.verified_reads,
            read_bytes: c.read_bytes,
            slot_read_bytes: c.slot_read_bytes,
            created: c.created,
            reused: c.reused,
            written_bytes: c.written_bytes,
            readback_bytes: c.readback_bytes,
        })
    }
}

struct Piece {
    role: usize,
    slot: usize,
    id: Option<Identity>,
    bytes: Option<Vec<u8>>,
}

struct Scan<'a> {
    loc: Locator,
    name: String,
    span: Range<usize>,
    expected: &'a [u8],
    pieces: Vec<Piece>,
    checks: u64,
    rejected: u64,
    found: Option<Fetched>,
}

impl<'a> Scan<'a> {
    fn new(loc: Locator, span: Range<usize>, expected: &'a [u8]) -> Self {
        Self {
            loc,
            name: loc.code_name(),
            span,
            expected,
            pieces: Vec::with_capacity(4),
            checks: 0,
            rejected: 0,
            found: None,
        }
    }

    fn try_pairs(&mut self, role: usize, slot: usize, id: Identity, bytes: &[u8]) {
        for prior in &self.pieces {
            let Some(other) = prior.bytes.as_deref() else {
                continue;
            };
            self.checks += 1;
            if let Some(verified) = math::decode(
                (prior.role, other),
                (role, bytes),
                &self.span,
                self.loc.len,
                self.expected,
            ) {
                self.found = Some(Fetched {
                    bytes: verified,
                    sources: [
                        Some((prior.slot, prior.id.expect("present"))),
                        Some((slot, id)),
                    ],
                });
                break;
            }
            self.rejected += 1;
        }
    }

    fn read(&mut self, pool: &Pool, role: usize, required: bool, decode: bool) -> Result<()> {
        let slot = self.loc.code_slots()[role];
        let mut piece = Piece {
            role,
            slot,
            id: None,
            bytes: None,
        };
        let member = match pool.slots[slot].as_ref() {
            Some(dir) if dir.available()? => Some(dir),
            _ if required => {
                return Err(Error::Storage("coded repair directory unavailable".into()));
            }
            _ => None,
        };
        let _read = member
            .map(|d| {
                d.0.files
                    .replacement
                    .read()
                    .map_err(|_| Error::NeedsRecovery)
            })
            .transpose()?;
        if let Some(dir) = member
            && let Some((file, meta)) = dir.regular(&self.name)?
        {
            let id = stamp(&meta);
            if self
                .pieces
                .iter()
                .any(|p| p.id.is_some_and(|q| (id.0, id.1) == (q.0, q.1)))
            {
                return Err(Error::Corrupt("coded shards share a file"));
            }
            piece.id = Some(id);
            let (base, length) = self.loc.extent.map_or((0, self.loc.len.div_ceil(2)), |e| {
                (e.offsets[role], e.lengths[role])
            });
            if meta.len() == length as u64 {
                let start = self.span.start / 2;
                let mut bytes = vec![0; self.span.end.div_ceil(2) - start];
                file.read_exact_at(&mut bytes, (base + start) as u64)
                    .storage()?;
                if identity(&file)? != id {
                    return Err(Error::Corrupt("coded shard changed during read"));
                }
                if decode && self.found.is_none() {
                    self.try_pairs(role, slot, id, &bytes);
                }
                piece.bytes = Some(bytes);
            }
        }
        self.pieces.push(piece);
        Ok(())
    }
}

impl Pool {
    fn code_counts(&self) -> std::sync::MutexGuard<'_, Counters> {
        self.code
            .as_ref()
            .expect("coded binding")
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn stage_code(&self, loc: Locator, bytes: &[u8]) -> Result<Staged> {
        let name = loc.code_name();
        let mut ids = Vec::with_capacity(4);
        let mut created = false;
        let mut previous = Vec::new();
        for (role, slot) in loc.code_slots().into_iter().enumerate() {
            let shard = math::encode(role, bytes);
            if role % 2 == 1
                && math::decode(
                    (role - 1, &previous),
                    (role, &shard),
                    &(0..loc.len),
                    loc.len,
                    &loc.digest,
                )
                .as_deref()
                    != Some(bytes)
            {
                return Err(Error::Corrupt("coded range round-trip mismatch"));
            }
            let (new, id) = self
                .member(slot)?
                .stage_named(&name, Locator::new(&shard), &shard)?;
            if ids
                .iter()
                .any(|(_, p): &(usize, Identity)| (id.0, id.1) == (p.0, p.1))
            {
                return Err(Error::Corrupt("coded shards share a file"));
            }
            ids.push((slot, id));
            created |= new;
            let mut c = self.code_counts();
            c.readback_bytes = c.readback_bytes.saturating_add(shard.len() as u64);
            if new {
                c.created = c.created.saturating_add(1);
                c.written_bytes = c.written_bytes.saturating_add(shard.len() as u64);
            } else {
                c.reused = c.reused.saturating_add(1);
            }
            drop(c);
            if role % 2 == 0 {
                previous = shard;
            }
            #[cfg(test)]
            crash(ids.len());
        }
        Ok(Staged {
            locator: loc,
            created,
            verified: Witness::Pool(ids),
        })
    }

    pub(super) fn confirm_code(&self, loc: Locator, ids: &[(usize, Identity)]) -> Result<()> {
        let name = loc.code_name();
        let assigned = loc.code_slots();
        let mut mask = 0u8;
        for &(slot, _) in ids {
            if !assigned.contains(&slot) || mask & (1 << slot) != 0 {
                return Err(Error::Corrupt("invalid coded publication witness"));
            }
            mask |= 1 << slot;
        }
        if !matches!(mask.count_ones(), 2 | 4) {
            return Err(Error::Corrupt("incomplete coded publication witness"));
        }
        for &(slot, id) in ids {
            let dir = self.member(slot)?;
            dir.check_binding()?;
            if identity(&dir.named_file(&name, loc.len.div_ceil(2))?)? != id {
                return Err(Error::Corrupt("coded shard changed before publication"));
            }
        }
        Ok(())
    }

    pub(super) fn fetch_code(
        &self,
        loc: Locator,
        span: Range<usize>,
        digest: &[u8],
    ) -> Result<Fetched> {
        let mut scan = Scan::new(loc, span, digest);
        for i in 0..4 {
            scan.read(self, i, false, true)?;
            if scan.found.is_some() {
                break;
            }
        }
        let mut c = self.code_counts();
        for p in &scan.pieces {
            if let Some(bytes) = &p.bytes {
                c.shard_reads = c.shard_reads.saturating_add(1);
                c.read_bytes = c.read_bytes.saturating_add(bytes.len() as u64);
                c.slot_read_bytes[p.slot] =
                    c.slot_read_bytes[p.slot].saturating_add(bytes.len() as u64);
            } else if p.id.is_none() {
                c.missing = c.missing.saturating_add(1);
            } else {
                c.invalid_lengths = c.invalid_lengths.saturating_add(1);
            }
        }
        c.pair_checks = c.pair_checks.saturating_add(scan.checks);
        c.pair_rejections = c.pair_rejections.saturating_add(scan.rejected);
        let result = scan.found.ok_or(Error::Corrupt("no verified coded pair"))?;
        c.verified_reads = c.verified_reads.saturating_add(1);
        Ok(result)
    }
}
