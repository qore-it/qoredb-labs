use super::*;
use pack::Manifest;
use std::thread;

const KEY: &str = "selection/v1";

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Enrollment {
    pub format: u8,
    pub authority: Authority,
    pub stores: Vec<StoreId>,
}

impl Enrollment {
    pub fn domain(&self) -> Result<String> {
        if self.format != 1
            || self.stores.len() != self.authority.all().count_ones() as usize
            || self
                .stores
                .iter()
                .enumerate()
                .any(|(i, s)| self.stores[..i].contains(s))
        {
            return Err(Failure::Corrupt);
        }
        tag(self)
    }
}

impl Authority {
    pub(super) fn all(self) -> u16 {
        if self == Self::Selector { 1 } else { 511 }
    }

    fn permits(self, missing: u16) -> bool {
        if missing & !self.all() != 0 {
            return false;
        }
        match self {
            Self::Ordered => missing.count_ones() <= 4,
            Self::Zones => [7u16, 56, 448].into_iter().any(|l| missing & !l == 0),
            Self::Grants => missing.count_ones() <= 1,
            Self::Selector => missing == 0,
        }
    }

    pub(super) fn step(self, width: u8) -> u8 {
        match self {
            Self::Ordered | Self::Zones => CAP,
            _ => width,
        }
    }

    fn release(self, width: u8, n: u32) -> u8 {
        match self {
            Self::Grants => width.min(n.saturating_sub(4) as u8 * CAP),
            Self::Selector if n >= 1 => width,
            Self::Ordered | Self::Zones if n >= 5 => CAP,
            _ => 0,
        }
    }

    pub(super) fn required(self, width: u8) -> usize {
        match self {
            Self::Grants => 4 + usize::from(width / CAP),
            Self::Selector => 1,
            _ => 5,
        }
    }

    pub(super) fn interval(
        self,
        m: &Manifest,
        wave: u8,
        positive: u16,
        missing: u16,
    ) -> Result<Interval> {
        if !self.permits(missing) || positive & (missing | !self.all()) != 0 {
            return Err(Failure::Coverage);
        }
        let step = self.step(m.width);
        if wave == 0 || wave > m.width / step {
            return Err(Failure::Invalid);
        }
        let base = (wave - 1) * step;
        let lower = base + self.release(m.width, positive.count_ones());
        let upper = base + self.release(m.width, (positive | missing).count_ones());
        let charge = upper - lower.min(m.indexed());
        if charge > CAP {
            return Err(Failure::Limit);
        }
        Ok(Interval {
            wave,
            positive,
            missing,
            lower,
            upper,
            charge,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Interval {
    pub wave: u8,
    pub positive: u16,
    pub missing: u16,
    pub lower: u8,
    pub upper: u8,
    pub charge: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Mark {
    pub manifest: Manifest,
    pub wave: u8,
    pub previous: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Claim {
    domain: String,
    member: u8,
    mark: Option<Mark>,
    sealed: Option<Interval>,
}

pub(super) struct Voter {
    store: Store,
    claim: Claim,
    sequence: u64,
}

pub(super) fn path(base: &Path, id: usize) -> PathBuf {
    base.join(format!("witness-{id}"))
}

impl Voter {
    pub fn open(base: &Path, config: &Enrollment, id: usize) -> Result<Option<Self>> {
        let root = path(base, id);
        if !root.try_exists()? {
            return Ok(None);
        }
        let store = Store::open_without_full_repair(root, OPTIONS)?;
        let info = store.info()?;
        if config.stores.get(id) != Some(&info.store_id)
            || info.recovery_mode != RecoveryMode::AllocatorSnapshot
        {
            return Err(Failure::Corrupt);
        }
        let domain = config.domain()?;
        let claim = if info.head == 0 {
            Claim {
                domain: domain.clone(),
                member: id as u8,
                mark: None,
                sealed: None,
            }
        } else {
            let value = store
                .point(store.pin(None)?, KEY, Selector::Latest)?
                .ok_or(Failure::Corrupt)?;
            if value.id.transaction != info.head {
                return Err(Failure::Corrupt);
            }
            decode(
                value
                    .operation
                    .payload()
                    .ok_or(Failure::Corrupt)?
                    .as_bytes(),
            )?
        };
        if claim.domain != domain || claim.member as usize != id {
            return Err(Failure::Stale);
        }
        if let Some(ref m) = claim.mark {
            m.manifest.check()?;
            if m.manifest.domain != domain
                || m.wave == 0
                || m.wave > m.manifest.width / config.authority.step(m.manifest.width)
                || m.previous
                    != if m.wave == 1 {
                        0
                    } else {
                        config.authority.all()
                    }
            {
                return Err(Failure::Corrupt);
            }
        }
        if info.head
            != claim.mark.as_ref().map_or(0, |m| u64::from(m.wave))
                + u64::from(claim.sealed.is_some())
        {
            return Err(Failure::Corrupt);
        }
        Ok(Some(Self {
            store,
            claim,
            sequence: info.head,
        }))
    }
    pub fn bit(&self) -> u16 {
        1 << self.claim.member
    }
    pub fn fresh(&self) -> bool {
        self.sequence == 0
    }
    pub fn sealed(&self) -> bool {
        self.claim.sealed.is_some()
    }
    pub fn frames(&self) -> Result<u64> {
        Ok(self.store.info()?.stored_frame_bytes)
    }

    fn write(&mut self, update: Update<'_>, start: Instant) -> Result<Completion> {
        if self.sealed() || self.sequence != self.store.info()?.head {
            return Err(Failure::Stale);
        }
        let mut after = self.claim.clone();
        match update {
            Update::Publish(m) => {
                if m.manifest.domain != after.domain
                    || u64::from(m.wave) != self.sequence + 1
                    || after
                        .mark
                        .as_ref()
                        .is_some_and(|old| old.manifest != m.manifest)
                {
                    return Err(Failure::Stale);
                }
                after.mark = Some(m.clone());
            }
            Update::Seal(s) => after.sealed = Some(s),
        }
        let payload = String::from_utf8(encode(&after)?).map_err(|_| Failure::Invalid)?;
        let request = CommitRequest {
            request_id: format!("expect/{}", self.sequence),
            mutations: vec![Mutation {
                entity: KEY.into(),
                event_time: None,
                operation: Operation::Put { payload },
            }],
        };
        let bytes = encode(&request)?.len() as u64;
        let mut t = crate::CommitTiming::default();
        let receipt = self.store.commit_with_timing(&request, &mut t)?;
        let waited = t.durable_commit.ok_or(Failure::Corrupt)?;
        if receipt.sequence != self.sequence + 1 || receipt.events != 1 {
            return Err(Failure::Corrupt);
        }
        self.claim = after;
        self.sequence = receipt.sequence;
        Ok(Completion {
            member: self.claim.member,
            sequence: self.sequence,
            bytes,
            finish_us: us(start),
            durable_ns: waited.as_nanos().try_into().map_err(|_| Failure::Limit)?,
        })
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Completion {
    pub member: u8,
    pub sequence: u64,
    pub bytes: u64,
    pub finish_us: u64,
    pub durable_ns: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Round {
    pub mask: u16,
    pub work: Vec<Completion>,
    pub elapsed_us: u64,
}

#[derive(Clone, Copy)]
pub(super) enum Update<'a> {
    Publish(&'a Mark),
    Seal(Interval),
}

pub(super) fn write(voters: &mut [Voter], which: u16, update: Update<'_>) -> Result<Round> {
    let start = Instant::now();
    let work = thread::scope(|scope| {
        let jobs: Vec<_> = voters
            .iter_mut()
            .filter(|v| which & v.bit() != 0)
            .map(|v| scope.spawn(move || v.write(update, start)))
            .collect();
        jobs.into_iter()
            .map(|job| job.join().map_err(|_| Failure::Unknown)?)
            .collect::<Result<Vec<_>>>()
    })?;
    if work.len() != which.count_ones() as usize {
        return Err(Failure::Unknown);
    }
    Ok(Round {
        mask: which,
        work,
        elapsed_us: us(start),
    })
}

pub(super) fn cover(voters: &[Voter], mode: Authority) -> Result<u16> {
    let masks = voters.iter().fold(0, |m, x| m | x.bit());
    if voters.len() != masks.count_ones() as usize || !mode.permits(mode.all() ^ masks) {
        return Err(Failure::Coverage);
    }
    Ok(masks)
}

pub(super) fn recover(voters: &[Voter], mode: Authority) -> Result<(Interval, Option<&Manifest>)> {
    let missing = mode.all() ^ cover(voters, mode)?;
    let high = voters
        .iter()
        .filter_map(|v| v.claim.mark.as_ref())
        .max_by_key(|m| m.wave);
    let interval = if let Some(m) = high {
        let mut positive = 0;
        for voter in voters {
            let prior = voter.claim.mark.as_ref();
            if prior.is_some_and(|p| p.manifest != m.manifest)
                || prior.map_or(0, |p| p.wave) < m.wave - 1
            {
                return Err(Failure::Corrupt);
            }
            if prior == Some(m) {
                positive |= voter.bit();
            }
        }
        mode.interval(&m.manifest, m.wave, positive, missing)?
    } else {
        Interval {
            wave: 0,
            positive: 0,
            missing,
            lower: 0,
            upper: 0,
            charge: 0,
        }
    };
    for voter in voters {
        if let Some(prior) = voter.claim.sealed
            && prior != interval
        {
            return Err(Failure::Stale);
        }
    }
    Ok((interval, high.map(|m| &m.manifest)))
}
