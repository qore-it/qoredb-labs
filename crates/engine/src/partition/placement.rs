//! The catalog owns the selected row or four-bit slot mask.
use super::*;
use crate::CodePlacement;
use sha2::{Digest, Sha256};
mod cursor;
mod replay;
mod solver;
mod window;
pub(crate) use cursor::CodeReplay;
pub use cursor::CodeReplayPage;
pub(super) use replay::Replay;
pub use window::CodeWindowStatus;
pub(super) use window::Decision;
pub(crate) use window::{Preview, Work as WindowWork};

const CYCLE: &[u8; 4] = b"QBC1";
const BALANCED: &[u8; 4] = b"QBB1";
const ONLINE: &[u8; 4] = b"QBO1";
const WINDOW: &[u8; 4] = b"QBW1";
const OVERHEAD: usize = 108;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Placement {
    mode: CodePlacement,
    odd: u64,
    loads: [u64; 16],
}

impl Placement {
    fn empty(mode: CodePlacement) -> Self {
        Self {
            mode,
            odd: 0,
            loads: [0; 16],
        }
    }

    fn next(self, completed: u64) -> u8 {
        match self.mode {
            CodePlacement::Cycle => (completed % 8) as u8,
            CodePlacement::Balanced => {
                self.loads[..8]
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| **v)
                    .expect("eight buckets")
                    .0 as u8
            }
            _ => unreachable!("expected eight-row placement"),
        }
    }

    fn overhead(self) -> usize {
        if self.mode.limit() == 0 {
            OVERHEAD
        } else {
            OVERHEAD + 64
        }
    }

    pub(super) fn wrap(self, inner: Vec<u8>) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.overhead() + inner.len());
        out.extend_from_slice(match self.mode {
            CodePlacement::Cycle => CYCLE,
            CodePlacement::Balanced => BALANCED,
            CodePlacement::Online => ONLINE,
            CodePlacement::Window => WINDOW,
            CodePlacement::Digest => unreachable!("digest has no marker"),
        });
        out.extend_from_slice(&self.odd.to_be_bytes());
        let count = if self.mode.limit() == 0 { 8 } else { 16 };
        for size in &self.loads[..count] {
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
        } else if bytes.starts_with(ONLINE) {
            CodePlacement::Online
        } else if bytes.starts_with(WINDOW) {
            CodePlacement::Window
        } else {
            return Ok((None, bytes));
        };
        let mut state = Self::empty(mode);
        let overhead = state.overhead();
        if !(overhead + 156..=overhead + 268).contains(&bytes.len()) {
            return Err(Error::Corrupt("invalid placement marker length"));
        }
        let (body, hash) = bytes.split_at(bytes.len() - 32);
        if Sha256::digest(body).as_slice() != hash {
            return Err(Error::Corrupt("coded placement checksum mismatch"));
        }
        let header = overhead - 32;
        let values = body[4..header].as_chunks::<8>().0;
        state.odd = u64::from_be_bytes(values[0]);
        for (slot, &bytes) in state.loads.iter_mut().zip(&values[1..]) {
            *slot = u64::from_be_bytes(bytes);
        }
        Ok((Some(state), &body[header..]))
    }

    pub(super) fn check(self, prefix: Prefix) -> Result<()> {
        let sum = self.loads.into_iter().map(u128::from).sum::<u128>();
        let file_bytes = prefix
            .bytes
            .checked_add(prefix.directory_bytes()?)
            .ok_or(Error::Corrupt("coded file byte count overflow"))?;
        let occupied = if self.mode.limit() == 0 {
            self.loads
                .iter()
                .enumerate()
                .all(|(i, &n)| (i < 8 && (i as u64) < prefix.partitions) == (n > 0))
        } else {
            self.loads.iter().filter(|n| **n > 0).count() as u64 <= prefix.partitions
        };
        if self.odd > prefix.partitions
            || 2 * sum != u128::from(file_bytes) + u128::from(self.odd)
            || !occupied
        {
            return Err(Error::Corrupt(
                "coded bucket totals disagree with external prefix",
            ));
        }
        Ok(())
    }

    fn push(&mut self, bucket: u8, len: usize) -> Result<()> {
        let value = &mut self.loads[(bucket & 15) as usize];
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

    pub(super) fn coded_bytes(&self) -> u128 {
        4 * self.loads.iter().copied().map(u128::from).sum::<u128>()
    }

    fn pop(mut self, loc: Locator, completed: u64) -> Result<Self> {
        let (mode, bucket) = loc.route.ok_or(Error::Corrupt("missing coded bucket"))?;
        let n = &mut self.loads[(bucket & 15) as usize];
        *n = n
            .checked_sub(loc.len().div_ceil(2) as u64)
            .ok_or(Error::Corrupt("coded bucket underflow"))?;
        self.odd = self
            .odd
            .checked_sub((loc.len() % 2) as u64)
            .ok_or(Error::Corrupt("coded padding underflow"))?;
        if mode != self.mode || (mode.limit() == 0 && self.next(completed) != bucket) {
            return Err(Error::Corrupt(
                "coded route disagrees with placement history",
            ));
        }
        Ok(self)
    }

    fn distribution(self) -> ([u64; 8], u64) {
        let mut slots = [0; 8];
        let mut links = [[0u64; 8]; 8];
        for (b, n) in self.loads.into_iter().enumerate().filter(|(_, n)| *n > 0) {
            for g in 0..4 {
                let i = self.mode.slot(b as u8, g);
                slots[i] += n;
                for h in g + 1..4 {
                    links[i][self.mode.slot(b as u8, h)] += n;
                }
            }
        }
        (slots, links.into_iter().flatten().max().unwrap_or(0))
    }
}

#[cfg(test)]
mod tests;

impl Routes {
    fn current(&self, tier: &Tier) -> Option<Placement> {
        self.placement.or_else(|| {
            (self.external.is_none() && tier.placement() != CodePlacement::Digest)
                .then(|| Placement::empty(tier.placement()))
        })
    }

    pub(super) fn advance(
        &mut self,
        tier: &Tier,
        loc: Locator,
        end: Prefix,
        decision: &Decision,
    ) -> Result<()> {
        if self.current(tier) != decision.base || loc.route != decision.selection {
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

    pub(super) fn retreat(
        &mut self,
        loc: Locator,
        previous: Option<Prefix>,
        table: &Table,
    ) -> Result<()> {
        if let Some(state) = self.placement {
            let prefix = previous.unwrap_or_else(|| Prefix::empty(self.sealed.id));
            let state = state.pop(loc, prefix.partitions)?;
            state.check(prefix)?;
            let mut replay = Replay::new(state, prefix.partitions);
            replay.visit(loc)?;
            let key = self.external.expect("mapped prefix").through;
            if Some(replay.finish(key, table, self)?.0) != self.placement {
                return Err(Error::Corrupt("backup slot census changed"));
            }
            self.placement = previous.map(|_| state);
        }
        if let Some(mut c) = self.extent {
            c.remove(loc)?;
            c.check(previous.unwrap_or_else(|| Prefix::empty(self.sealed.id)))?;
            self.extent = previous.map(|_| c);
        }
        self.external = previous;
        Ok(())
    }

    pub(super) fn check_locator(&self, key: u64, loc: Locator) -> Result<()> {
        match (self.placement, loc.route) {
            (None, None) => Ok(()),
            (Some(s), Some((mode, bucket)))
                if mode == s.mode
                    && s.loads[(bucket & 15) as usize] >= loc.len().div_ceil(2) as u64 =>
            {
                if let Some(p) = self.external
                    && key == p.through
                {
                    if u64::from(bucket >> 4) > self.sealed.partitions - p.partitions {
                        return Err(Error::Corrupt("coded horizon exceeds sealed backlog"));
                    }
                    s.pop(loc, p.partitions - 1)?;
                }
                if u64::from(bucket >> 4) > self.sealed.through.saturating_sub(key) {
                    return Err(Error::Corrupt("coded horizon past sealed history"));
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask_bytes: Option<[u64; 16]>,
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
            let mode = state.map_or(requested, |s| s.mode);
            let loads = state.map_or([0; 16], |s| s.loads);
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
                mode,
                durable: state.is_some(),
                marker_bytes: state.map_or(0, |p| p.overhead() as u64),
                odd_ranges: state.map_or(0, |s| s.odd),
                bucket_bytes: std::array::from_fn(|i| loads[i] + loads[i + 8]),
                mask_bytes: (mode.limit() > 0).then_some(loads),
                slot_bytes,
                peak_link_bytes,
            })
        })
    }
}
