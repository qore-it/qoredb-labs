//! A test-only second layout over the exact pages of a Keel publication.
mod replay;
mod screen;
mod survivors;
pub(super) mod workload;

use super::{Blob, Error, Lane, Node, Result, compact};
use crate::next::{INDEX_BANK_BYTES, StoreId, banks, disk::digest};
use std::collections::{BTreeMap, BTreeSet};

const BLOCK: u64 = 4096;
const LOCATION: usize = 10;
const BAD: Error = Error::Corrupt("invalid Tuck path");

#[derive(Default)]
pub(in crate::next) struct Capture {
    pub(in crate::next) reads: Vec<Blob>,
    pub(in crate::next) writes: Vec<(Blob, Vec<u8>)>,
    pub(in crate::next) packs: Vec<Blob>,
    pub(in crate::next) covered_positions: Vec<u64>,
    pub(in crate::next) skein: crate::next::skein::Trace,
    pub(in crate::next) eyelet: crate::next::eyelet::Trace,
}

impl Capture {
    pub(super) fn append_trace(&self, head: &crate::next::Head, trace: &mut Vec<u8>) {
        for n in [
            head.revision,
            head.positions,
            head.events,
            head.pairs,
            self.reads.len() as u64,
            self.writes.len() as u64,
        ] {
            trace.extend(n.to_le_bytes());
        }
        for pin in &self.reads {
            trace.extend(pin.id.to_le_bytes());
            trace.extend(pin.revision.to_le_bytes());
        }
        for (pin, _) in &self.writes {
            trace.extend(pin.id.to_le_bytes());
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Address {
    bank: u64,
    offset: u16,
}

impl Address {
    fn append(self, raw: &mut Vec<u8>) {
        raw.extend(self.bank.to_le_bytes());
        raw.extend(self.offset.to_le_bytes());
    }

    fn parse(raw: &[u8]) -> Result<Self> {
        let (bank, offset) = raw.split_at_checked(8).ok_or(BAD)?;
        Ok(Self {
            bank: u64::from_le_bytes(bank.try_into().map_err(|_| BAD)?),
            offset: u16::from_le_bytes(offset.try_into().map_err(|_| BAD)?),
        })
    }
}

// `pin.id` is the logical twin; only `at` addresses physical storage.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Member {
    pin: Blob,
    at: Address,
}

type Known = BTreeMap<u64, Member>;
type Banks = BTreeMap<u64, Vec<u8>>;

fn remember(known: &mut Known, m: Member) -> Result<()> {
    if let Some(old) = known.get(&m.pin.id) {
        if *old != m {
            return Err(BAD);
        }
    } else {
        known.insert(m.pin.id, m);
    }
    Ok(())
}

impl Member {
    fn read(&self, domain: StoreId, media: &Banks) -> Result<(Node, Vec<Member>)> {
        self.pin.validate()?;
        let offset = usize::from(self.at.offset);
        let end = offset.checked_add(self.pin.bytes as usize).ok_or(BAD)?;
        if self.pin.lane != Lane::Index
            || (offset == 0) != (self.at.bank == self.pin.id)
            || (offset != 0 && end > BLOCK as usize)
            || end > INDEX_BANK_BYTES as usize
        {
            return Err(BAD);
        }
        let frame = media
            .get(&self.at.bank)
            .and_then(|v| v.get(offset..end))
            .ok_or(BAD)?;
        if digest(frame) != self.pin.digest {
            return Err(BAD);
        }
        let raw = banks::unframe(domain, &self.pin, frame.to_vec())?;
        let (here, tail) = raw.split_at_checked(LOCATION).ok_or(BAD)?;
        if Address::parse(here)? != self.at {
            return Err(BAD);
        }
        let (&count, tail) = tail.split_first().ok_or(BAD)?;
        let (addresses, node) = tail
            .split_at_checked(usize::from(count) * LOCATION)
            .ok_or(BAD)?;
        let node = compact::decode(node)?;
        if node.children.len() != usize::from(count) {
            return Err(BAD);
        }
        let mut children = vec![];
        for (child, bytes) in node
            .children
            .iter()
            .zip(addresses.as_chunks::<LOCATION>().0)
        {
            if child.pin.revision > self.pin.revision {
                return Err(BAD);
            }
            children.push(Self {
                pin: child.pin.clone(),
                at: Address::parse(bytes)?,
            });
        }
        Ok((node, children))
    }
}

#[derive(Default)]
struct Stage {
    // Only the current publication, never a resident locator for old pages.
    output: Banks,
    paths: BTreeMap<u64, Vec<u64>>,
    members: Known,
}

impl Stage {
    fn add(
        &mut self,
        domain: StoreId,
        id: u64,
        revision: u64,
        mut node: Node,
        known: &Known,
    ) -> Result<Member> {
        let mut addresses = Vec::new();
        let mut eligible = Vec::new();
        for link in &mut node.children {
            let child = if link.pin.revision == revision {
                eligible.append(&mut self.paths.remove(&link.pin.id).ok_or(BAD)?);
                self.members.get(&link.pin.id)
            } else {
                known.get(&link.pin.id)
            }
            .ok_or(BAD)?;
            if child.pin.revision != link.pin.revision || child.pin.revision > revision {
                return Err(BAD);
            }
            link.pin = child.pin.clone();
            child.at.append(&mut addresses);
        }
        let body = compact::encode(&node)?;
        let size = banks::HEADER + LOCATION + 1 + addresses.len() + body.len();
        let bank = eligible
            .iter()
            .copied()
            .filter(|b| self.output[b].len() + size <= BLOCK as usize)
            .min_by_key(|&b| (BLOCK as usize - self.output[&b].len(), b))
            .unwrap_or(id);
        if bank == id {
            if self.output.contains_key(&id) {
                return Err(BAD);
            }
            eligible.push(id);
        }
        let buffer = self.output.entry(bank).or_default();
        let at = Address {
            bank,
            offset: buffer.len().try_into().map_err(|_| BAD)?,
        };
        let mut raw = Vec::with_capacity(size - banks::HEADER);
        at.append(&mut raw);
        raw.push(node.children.len() as u8);
        raw.extend(addresses);
        raw.extend(body);
        let frame = banks::frame(domain, revision, id, raw)?;
        let pin = Blob {
            lane: Lane::Index,
            id,
            revision,
            bytes: frame.len() as u64,
            digest: digest(&frame),
        };
        buffer.extend(frame);
        let member = Member { pin, at };
        if self.members.insert(id, member.clone()).is_some() {
            return Err(BAD);
        }
        self.paths.insert(id, eligible);
        Ok(member)
    }

    fn write(&self, media: &mut Banks) {
        for (&bank, bytes) in &self.output {
            let buf = media.entry(bank).or_default();
            // A shorter overwrite does not release or zero an earlier tail.
            buf.resize(buf.len().max(bytes.len()), 0);
            buf[..bytes.len()].copy_from_slice(bytes);
        }
    }
}

#[derive(PartialEq, Eq)]
struct Seal {
    count: usize,
    bytes: u64,
    commitment: String,
}

fn seal(members: &Known) -> Seal {
    let mut data = vec![];
    let mut bytes = 0;
    for m in members.values() {
        bytes += m.pin.bytes;
        data.extend(m.pin.id.to_le_bytes());
        data.extend(m.pin.revision.to_le_bytes());
        data.extend(m.pin.bytes.to_le_bytes());
        data.extend(m.pin.digest.as_bytes());
        m.at.append(&mut data);
    }
    Seal {
        count: members.len(),
        bytes,
        commitment: digest(&data),
    }
}

// Recovery gets only a fixed-size seal and the selected roots. The
// comparison with Keel also checks the root descriptors and all old links.
fn verify(
    domain: StoreId,
    media: &Banks,
    roots: &[Member],
    revision: u64,
    expected: &Seal,
) -> Result<()> {
    let mut pending: Vec<(_, Option<super::Link>)> =
        roots.iter().cloned().map(|m| (m, None)).collect();
    let mut seen = BTreeSet::new();
    let mut found = Known::new();
    let mut bytes = 0;
    while let Some((m, link)) = pending.pop() {
        m.pin.validate()?;
        if !seen.insert(m.pin.id / 2) {
            return Err(BAD);
        }
        if m.pin.revision < revision {
            continue;
        }
        bytes += m.pin.bytes;
        if m.pin.revision != revision || found.len() >= expected.count || bytes > expected.bytes {
            return Err(BAD);
        }
        let (node, children) = m.read(domain, media)?;
        if let Some(link) = link
            && (node.level != link.level
                || node.count != link.count
                || node.lo != link.lo
                || node.hi != link.hi)
        {
            return Err(BAD);
        }
        found.insert(m.pin.id, m);
        pending.extend(
            children
                .into_iter()
                .zip(node.children.into_iter().map(Some)),
        );
    }
    if seal(&found) != *expected {
        return Err(BAD);
    }
    Ok(())
}
