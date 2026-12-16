//! An eight-row binary orthogonal array. The catalog owns the selected row.
use super::*;
use crate::CodePlacement;
use sha2::{Digest, Sha256};

const CYCLE: &[u8; 4] = b"QBC1";
const BALANCED: &[u8; 4] = b"QBB1";
const HEADER: usize = 4 + 8 + 8 * 8;
const OVERHEAD: usize = HEADER + 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Placement {
    mode: CodePlacement,
    odd: u64,
    loads: [u64; 8],
}

impl Placement {
    fn empty(mode: CodePlacement) -> Self {
        Self {
            mode,
            odd: 0,
            loads: [0; 8],
        }
    }

    fn next(self, completed: u64) -> u8 {
        match self.mode {
            CodePlacement::Cycle => (completed % 8) as u8,
            CodePlacement::Balanced => {
                self.loads
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| **v)
                    .expect("eight buckets")
                    .0 as u8
            }
            CodePlacement::Digest => unreachable!("no digest placement state"),
        }
    }

    pub(super) fn wrap(self, inner: Vec<u8>) -> Vec<u8> {
        let mut out = Vec::with_capacity(OVERHEAD + inner.len());
        out.extend_from_slice(if self.mode == CodePlacement::Cycle {
            CYCLE
        } else {
            BALANCED
        });
        out.extend_from_slice(&self.odd.to_be_bytes());
        for size in self.loads {
            out.extend_from_slice(&size.to_be_bytes());
        }
        out.extend_from_slice(&inner);
        out.extend_from_slice(&Sha256::digest(&out));
        out
    }

    pub(super) fn split(bytes: &[u8]) -> Result<(Option<Self>, &[u8])> {
        let mode = if bytes.starts_with(CYCLE) {
            CodePlacement::Cycle
        } else if bytes.starts_with(BALANCED) {
            CodePlacement::Balanced
        } else {
            return Ok((None, bytes));
        };
        if !(OVERHEAD + 156..=OVERHEAD + 268).contains(&bytes.len()) {
            return Err(Error::Corrupt("invalid placement marker length"));
        }
        let (body, hash) = bytes.split_at(bytes.len() - 32);
        if Sha256::digest(body).as_slice() != hash {
            return Err(Error::Corrupt("coded placement checksum mismatch"));
        }
        let values = body[4..HEADER].as_chunks::<8>().0;
        let odd = u64::from_be_bytes(values[0]);
        let loads = std::array::from_fn(|i| u64::from_be_bytes(values[i + 1]));
        Ok((Some(Self { mode, odd, loads }), &body[HEADER..]))
    }

    pub(super) fn check(self, prefix: Prefix) -> Result<()> {
        let sum = self.loads.into_iter().map(u128::from).sum::<u128>();
        let file_bytes = prefix
            .bytes
            .checked_add(prefix.directory_bytes()?)
            .ok_or(Error::Corrupt("coded file byte count overflow"))?;
        if self.odd > prefix.partitions
            || 2 * sum != u128::from(file_bytes) + u128::from(self.odd)
            || self
                .loads
                .iter()
                .enumerate()
                .any(|(i, &n)| ((i as u64) < prefix.partitions) != (n > 0))
        {
            return Err(Error::Corrupt(
                "coded bucket totals disagree with external prefix",
            ));
        }
        Ok(())
    }

    fn push(&mut self, bucket: u8, len: usize) -> Result<()> {
        let value = &mut self.loads[bucket as usize];
        *value = value
            .checked_add(len.div_ceil(2) as u64)
            .ok_or(Error::Corrupt("coded load overflow"))?;
        self.odd = self
            .odd
            .checked_add((len % 2) as u64)
            .ok_or(Error::Corrupt("coded padding overflow"))?;
        Ok(())
    }

    pub(super) fn replay_start(self) -> Self {
        Self::empty(self.mode)
    }

    pub(super) fn replay(&mut self, loc: Locator, ordinal: u64) -> Result<()> {
        let bucket = self.next(ordinal);
        if loc.route != Some((self.mode, bucket)) {
            return Err(Error::Corrupt("unexpected coded assignment during audit"));
        }
        self.push(bucket, loc.len())
    }

    fn pop(mut self, loc: Locator, completed: u64) -> Result<Self> {
        let (mode, bucket) = loc.route.ok_or(Error::Corrupt("missing coded bucket"))?;
        let n = &mut self.loads[bucket as usize];
        *n = n
            .checked_sub(loc.len().div_ceil(2) as u64)
            .ok_or(Error::Corrupt("coded bucket underflow"))?;
        self.odd = self
            .odd
            .checked_sub((loc.len() % 2) as u64)
            .ok_or(Error::Corrupt("coded padding underflow"))?;
        if mode != self.mode || self.next(completed) != bucket {
            return Err(Error::Corrupt(
                "coded route disagrees with placement history",
            ));
        }
        Ok(self)
    }

    fn distribution(self) -> ([u64; 8], u64) {
        let mut slots = [0; 8];
        let mut links = [[0u64; 8]; 8];
        for (b, n) in self.loads.into_iter().enumerate() {
            for g in 0..4 {
                let i = Locator::bucket_slot(b as u8, g);
                slots[i] += n;
                for h in g + 1..4 {
                    links[i][Locator::bucket_slot(b as u8, h)] += n;
                }
            }
        }
        (slots, links.into_iter().flatten().max().unwrap_or(0))
    }
}

#[cfg(test)]
mod tests;

impl Routes {
    pub(super) fn assignment(&self, tier: &Tier) -> Option<(CodePlacement, u8)> {
        let completed = self.external.map_or(0, |p| p.partitions);
        let state = match self.placement {
            Some(s) => s,
            None if completed == 0 && tier.placement() != CodePlacement::Digest => {
                Placement::empty(tier.placement())
            }
            None => return None,
        };
        Some((state.mode, state.next(completed)))
    }

    pub(super) fn advance(&mut self, tier: &Tier, loc: Locator, end: Prefix) -> Result<()> {
        if loc.route != self.assignment(tier) {
            return Err(Error::Corrupt("staged coded assignment changed"));
        }
        if let Some((mode, bucket)) = loc.route {
            let state = self.placement.get_or_insert(Placement::empty(mode));
            state.push(bucket, loc.len())?;
            state.check(end)?;
        }
        self.external = Some(end);
        Ok(())
    }

    pub(super) fn retreat(&mut self, loc: Locator, previous: Option<Prefix>) -> Result<()> {
        if let Some(state) = self.placement {
            let prefix = previous.unwrap_or_else(|| Prefix::empty(self.sealed.id));
            let state = state.pop(loc, prefix.partitions)?;
            state.check(prefix)?;
            self.placement = previous.map(|_| state);
        }
        self.external = previous;
        Ok(())
    }

    pub(super) fn check_locator(&self, key: u64, loc: Locator) -> Result<()> {
        match (self.placement, loc.route) {
            (None, None) => Ok(()),
            (Some(s), Some((mode, bucket)))
                if mode == s.mode && s.loads[bucket as usize] >= loc.len().div_ceil(2) as u64 =>
            {
                if let Some(p) = self.external
                    && key == p.through
                {
                    s.pop(loc, p.partitions - 1)?;
                }
                Ok(())
            }
            _ => Err(Error::Corrupt("locator outside coded placement")),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CodePlacementStatus {
    pub store_id: StoreId,
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub enabled: bool,
    pub mode: CodePlacement,
    pub durable: bool,
    pub marker_bytes: u64,
    pub odd_ranges: u64,
    pub bucket_bytes: [u64; 8],
    pub slot_bytes: [u64; 8],
    pub peak_link_bytes: u64,
}

impl Store {
    /// Select the policy before the first external transfer, or confirm the existing one.
    pub fn with_code_placement(mut self, mode: CodePlacement) -> Result<Self> {
        let current = self.code_placement()?;
        let tier = self
            .tier
            .as_mut()
            .filter(|t| t.coded())
            .ok_or(Error::Invalid("code placement requires --tier-code"))?;
        if current.external_ranges != 0 && current.mode != mode {
            return Err(Error::Invalid(
                "code placement conflicts with the external prefix",
            ));
        }
        tier.set_placement(mode);
        Ok(self)
    }

    pub fn code_placement(&self) -> Result<CodePlacementStatus> {
        if self.extents.is_some() {
            return Err(Error::Unsupported(
                "code placement requires an ordinary store",
            ));
        }
        self.observe(|| {
            let read = self.db.begin_read().storage()?;
            let info = schema::read_info(&read)?;
            let routes = marker(&read.open_table(METADATA).storage()?)?;
            let prefix = routes
                .and_then(|r| r.external)
                .unwrap_or_else(|| Prefix::empty(info.store_id));
            let state = routes.and_then(|r| r.placement);
            let tier = self.tier.as_ref().filter(|t| t.coded());
            if prefix.id != info.store_id
                || prefix.through > info.head
                || prefix.bytes > info.stored_frame_bytes
                || (tier.is_none() && state.is_some())
            {
                return Err(Error::Corrupt("invalid code placement prefix"));
            }
            let requested = tier.map_or(CodePlacement::Digest, Tier::placement);
            let (slot_bytes, peak_link_bytes) = state.map_or(([0; 8], 0), Placement::distribution);
            Ok(CodePlacementStatus {
                store_id: info.store_id,
                head: info.head,
                external_through: prefix.through,
                external_ranges: prefix.partitions,
                external_bytes: prefix
                    .bytes
                    .checked_add(prefix.directory_bytes()?)
                    .ok_or(Error::Corrupt("tier bytes overflow"))?,
                enabled: tier.is_some(),
                mode: state.map_or(requested, |s| s.mode),
                durable: state.is_some(),
                marker_bytes: if state.is_some() { OVERHEAD as u64 } else { 0 },
                odd_ranges: state.map_or(0, |s| s.odd),
                bucket_bytes: state.map_or([0; 8], |s| s.loads),
                slot_bytes,
                peak_link_bytes,
            })
        })
    }
}
