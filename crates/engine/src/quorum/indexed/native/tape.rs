use super::*;
use std::{fs::File, os::unix::fs::MetadataExt};

const PREFIX: usize = 74;
const MAX_RECORD: usize = 7 * PAGE;
const SEAL: usize = 136;

/// Bounded research image. Only an independently supplied closed anchor selects it.
pub struct Archive {
    pub(super) segments: Vec<Segment>,
    pub(super) tip: Head,
    policy: Policy,
    member: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Recovery {
    pub selected: u64,
    pub unresolved: u64,
    pub recognized_bytes: u64,
}

fn parse(raw: &[u8]) -> Result<Bound> {
    require((2 * PAGE..=6 * PAGE).contains(&raw.len()))?;
    let n = u32::from_le_bytes(raw[..4].try_into().expect("page length")) as usize;
    require(n <= PAGE - 4)?;
    let page: PageIndex = serde_json::from_slice(&raw[4..4 + n]).map_err(|_| Failure::Corrupt)?;
    page.check()?;
    require(
        page.page()?.as_slice() == &raw[..PAGE]
            && page.body_bytes == raw.len() - PAGE
            && page.body_sha256 == hash(&raw[PAGE..]),
    )?;
    Ok(Bound {
        index: page,
        stamp: hash(&raw[..PAGE]),
        bytes: raw.to_vec(),
    })
}

fn encode_record(s: &Segment, member: u8, policy: Policy, previous: &str) -> Result<Vec<u8>> {
    envelope(&s.record, &s.metadata, member, policy, previous)
}

pub(super) fn envelope(
    record: &Bound,
    metadata: &Metadata,
    member: u8,
    policy: Policy,
    previous: &str,
) -> Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(MAX_RECORD);
    bytes.extend(b"Q71R");
    bytes.extend([member, policy.code()]);
    bytes.extend((record.bytes.len() as u32).to_le_bytes());
    bytes.extend(previous.as_bytes());
    bytes.extend(&record.bytes);
    bytes.extend(metadata.bytes());
    bytes.extend(hash(&bytes).as_bytes());
    if bytes.len() > MAX_RECORD || bytes.len() - record.bytes.len() > PAGE {
        return Err(Failure::Limit);
    }
    Ok(bytes)
}

impl Archive {
    pub fn build(image: &Image, member: u8, policy: Policy) -> Result<Self> {
        Self::from_records(&image.records, &image.anchor, member, policy)
    }

    fn from_records(
        records: &[Vec<u8>],
        anchor: &Anchor,
        member: u8,
        policy: Policy,
    ) -> Result<Self> {
        require(member < 2 && (1..=WINDOWS).contains(&records.len()) && anchor.term > 0)?;
        let mut parent = Head::initial(anchor.config.domain);
        let mut previous = None;
        let mut ids = BTreeSet::new();
        let mut keys = BTreeSet::new();
        let mut size = 0;
        let mut segments = vec![];
        for raw in records {
            let record = parse(raw)?;
            let page = &record.index;
            require(
                page.config == anchor.config
                    && page.term == anchor.term
                    && page.parent == parent
                    && page.previous == previous
                    && page.requests.iter().all(|e| ids.insert(e.0))
                    && page.keys.iter().all(|key| keys.insert(key.0)),
            )?;
            let metadata = Metadata::build(&record, policy)?;
            previous = Some(record.stamp.clone());
            parent = page.tip.clone();
            size += raw.len() as u64;
            segments.push(Segment { record, metadata });
        }
        require(
            parent == anchor.tip && previous.as_ref() == Some(&anchor.last) && size == anchor.bytes,
        )?;
        Ok(Self {
            member,
            policy,
            segments,
            tip: parent,
        })
    }

    /// One frame per acceptance. The previous complete frame is bound by digest.
    pub fn frames(&self) -> Result<Vec<Vec<u8>>> {
        let mut previous = "0".repeat(64);
        let mut frames = vec![];
        for s in &self.segments {
            let bytes = encode_record(s, self.member, self.policy, &previous)?;
            previous = hash(&bytes);
            frames.push(bytes);
        }
        Ok(frames)
    }

    pub fn terminal(&self) -> Result<Vec<u8>> {
        let frames = self.frames()?;
        Self::seal(
            self.member,
            self.policy,
            &self.tip,
            frames.last().ok_or(Failure::Corrupt)?,
        )
    }

    pub(in crate::quorum::indexed) fn seal(
        member: u8,
        policy: Policy,
        tip: &Head,
        last: &[u8],
    ) -> Result<Vec<u8>> {
        let mut seal = b"Q71S".to_vec();
        seal.extend([member, policy.code(), 0, 1]);
        seal.extend(hash(last).as_bytes());
        seal.extend(tip.digest.as_bytes());
        require(seal.len() == SEAL)?;
        Ok(seal)
    }

    /// Append to a private copy of a closed predecessor, replacing its terminal seal.
    pub fn extension(&self, old: &Self, prior_debt: u64) -> Result<(u64, Vec<u8>)> {
        if self.member != old.member || self.policy != old.policy || old.tip.slot >= self.tip.slot {
            return Err(Failure::Stale);
        }
        let advanced = self.tip.slot - old.tip.slot;
        if advanced
            .checked_add(prior_debt)
            .is_none_or(|n| n > MAX_TAIL)
        {
            return Err(Failure::Limit);
        }
        let frames = self.frames()?;
        let before = old.frames()?;
        require(frames.starts_with(&before))?;
        let offset = before.iter().map(|r| r.len() as u64).sum();
        let mut bytes = frames[before.len()..].concat();
        bytes.extend(self.terminal()?);
        Ok((offset, bytes))
    }

    pub fn open(file: &File, anchor: &Anchor, member: u8, policy: Policy) -> Result<Self> {
        let meta = file.metadata().map_err(|_| Failure::Unavailable)?;
        require(
            meta.is_file()
                && meta.nlink() == 1
                && meta.len() <= (WINDOWS * MAX_RECORD + SEAL) as u64,
        )?;
        let bytes = reader::read(file, 0, meta.len() as usize)?;
        let mut left = bytes.as_slice();
        let mut records = vec![];
        let mut previous = "0".repeat(64);
        while left.starts_with(b"Q71R") {
            require(left.len() >= PREFIX && records.len() < WINDOWS)?;
            let n = u32::from_le_bytes(left[6..10].try_into().expect("checked header")) as usize;
            let raw = left.get(PREFIX..PREFIX + n).ok_or(Failure::Corrupt)?;
            let record = parse(raw)?;
            let metadata = Metadata::build(&record, policy)?;
            let expected = encode_record(&Segment { record, metadata }, member, policy, &previous)?;
            require(left.starts_with(&expected))?;
            previous = hash(&expected);
            records.push(raw.to_vec());
            left = &left[expected.len()..];
        }
        let archive = Self::from_records(&records, anchor, member, policy)?;
        require(
            left == archive.terminal()?
                && file.metadata().map_err(|_| Failure::Unavailable)?.len() == meta.len(),
        )?;
        Ok(archive)
    }

    /// Compare an interrupted copy to an audited donor, never infer a durable prefix.
    pub fn recovery(&self, copy: &[u8], durable: usize, prior_debt: u64) -> Result<Recovery> {
        let prefix = copy.get(..durable).ok_or(Failure::Corrupt)?;
        let mut at = 0;
        let mut positions = 0;
        for frame in self.frames()? {
            if at == durable {
                break;
            }
            require(prefix[at..].starts_with(&frame))?;
            at += frame.len();
            positions += MAX_TAIL;
        }
        let sealed = if at < durable {
            require(positions == self.tip.slot && prefix[at..] == self.terminal()?)?;
            true
        } else {
            false
        };
        let unresolved = if sealed || positions == 0 {
            0
        } else {
            MAX_TAIL
        };
        if prior_debt
            .checked_add(unresolved)
            .is_none_or(|n| n > MAX_TAIL)
        {
            return Err(Failure::Limit);
        }
        Ok(Recovery {
            selected: positions - unresolved,
            unresolved,
            recognized_bytes: durable as u64,
        })
    }
}
