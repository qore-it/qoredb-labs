//! Bounded indexed representation of inline outcomes.
//! An archive is not a vote, an election or a current read barrier.
use super::*;
use std::collections::BTreeSet;

#[cfg(feature = "domain-trial")]
pub mod generation;
#[cfg(feature = "domain-trial")]
pub mod mount;
pub mod native;
pub(super) mod online;
mod reader;
mod record;
mod slices;
pub(super) use slices::{Slices, Verified, decode_vote};
mod recovery;
pub use native::Construction;
pub use online::{Field, Serving, Stamp};
pub use reader::Reader;
pub use recovery::Coverage;
#[cfg(test)]
mod tests;

const PAGE: usize = 4096;
const WINDOWS: usize = 3;
const TAG: &str = "quorum/indexed/v1";
const WIDTH: usize = MAX_TAIL as usize;

fn require(valid: bool) -> Result<()> {
    if valid { Ok(()) } else { Err(Failure::Corrupt) }
}

pub(super) fn canonical<T: Serialize>(v: &T) -> Result<Vec<u8>> {
    serde_json::to_value(v)
        .and_then(|j| serde_json::to_vec(&j))
        .map_err(|_| Failure::Invalid)
}

fn hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex_digest(&Sha256::digest(bytes))
}

fn hex_digest(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(64);
    for &b in bytes {
        hex.push(char::from_digit(u32::from(b >> 4), 16).expect("nibble"));
        hex.push(char::from_digit(u32::from(b & 15), 16).expect("nibble"));
    }
    hex
}

#[derive(Serialize, Deserialize)]
struct Entry(u64, usize, usize, String, Verdict);

#[derive(Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
struct Key(u8, i64, usize, u16);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PageIndex {
    schema: String,
    config: Config,
    term: u64,
    parent: Head,
    tip: Head,
    previous: Option<String>,
    proof: Option<[u8; 2]>,
    body_bytes: usize,
    body_sha256: String,
    requests: Vec<Entry>,
    keys: Vec<Key>,
}

impl PageIndex {
    fn page(&self) -> Result<[u8; PAGE]> {
        let bytes = canonical(self)?;
        if bytes.len() > PAGE - 4 {
            return Err(Failure::Limit);
        }
        let mut page = [0; PAGE];
        page[..4].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        page[4..4 + bytes.len()].copy_from_slice(&bytes);
        Ok(page)
    }

    fn check(&self) -> Result<()> {
        require(
            self.schema == TAG
                && self.requests.len() == WIDTH
                && self.keys.len() <= WIDTH * 4
                && self.body_bytes > 0
                && self.body_bytes <= 7 * PAGE
                && self.body_bytes.is_multiple_of(PAGE)
                && self.tip.slot
                    == self
                        .parent
                        .slot
                        .checked_add(MAX_TAIL)
                        .ok_or(Failure::Limit)?
                && self.tip.policy == 0
                && self.proof == self.previous.as_ref().map(|_| [0, 1]),
        )?;
        let mut end = 0;
        for (i, Entry(id, start, len, stamp, verdict)) in self.requests.iter().enumerate() {
            let writes = self.keys.iter().filter(|k| k.2 == i).count();
            require(
                *id != 0
                    && *start == end
                    && *len > 0
                    && stamp.len() == 64
                    && (*verdict == Verdict::Committed) == (writes != 0)
                    && writes <= 4
                    && (0..writes)
                        .all(|j| self.keys.iter().any(|k| k.2 == i && usize::from(k.3) == j)),
            )?;
            end = end.checked_add(*len).ok_or(Failure::Limit)?;
            require(end <= self.body_bytes)?;
        }
        require(
            end.next_multiple_of(PAGE) == self.body_bytes
                && self.keys.iter().all(|k| k.2 < WIDTH && k.0 < 255)
                && self.keys.windows(2).all(|p| p[0].0 < p[1].0),
        )
    }
}

/// The caller must supply the trusted selection, not discover it from a file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Anchor {
    config: Config,
    term: u64,
    tip: Head,
    last: String,
    bytes: u64,
}

pub struct Image {
    pub records: Vec<Vec<u8>>,
    pub bindings: Vec<(u64, Vec<u8>)>,
    pub anchor: Anchor,
}

/// Input is a pinned, audited D047 transcript for one responder.
pub fn capture(
    config: Config,
    term: u64,
    member: u8,
    trace: &[(Packet, Response)],
) -> Result<Image> {
    config.check()?;
    if config.design != Design::Complete || member > 1 || term == 0 {
        return Err(Failure::Invalid);
    }
    let mut builder = Builder {
        image: Image {
            records: vec![],
            bindings: vec![],
            anchor: Anchor {
                config,
                term,
                tip: Head::initial(config.domain),
                last: String::new(),
                bytes: 0,
            },
        },
        ids: BTreeSet::new(),
        keys: BTreeSet::new(),
    };
    for (inputs, batch, head) in
        checked_windows(config, term, member, &builder.image.anchor.tip, trace)?
    {
        builder.append(inputs, batch, head)?;
    }
    Ok(builder.image)
}

fn checked_windows<'a>(
    config: Config,
    term: u64,
    member: u8,
    start: &Head,
    trace: &'a [(Packet, Response)],
) -> Result<Vec<(&'a [tx::Input], &'a Batch, &'a Head)>> {
    let mut calls = vec![];
    for (p, r) in trace {
        require(
            p.config == config
                && r.config == config
                && p.member == member
                && r.member == member
                && p.term == term
                && r.term == term,
        )?;
        if !matches!(
            p.call,
            Call::Inspect | Call::Grant(..) | Call::Read(..) | Call::Observe(..)
        ) {
            calls.push((&p.call, r.value.as_ref().map_err(|_| Failure::Corrupt)?));
        }
    }
    let (rounds, rest) = calls.as_chunks::<3>();
    if !rest.is_empty() || !(1..=WINDOWS).contains(&rounds.len()) {
        return Err(Failure::Limit);
    }
    let mut result = vec![];
    let mut prior = start;
    for &[(offer, offered), (publish, accepted), (learn, closed)] in rounds {
        let (
            Call::Offer(origin, CutMode::InlineSeal, inputs),
            Value::Offered(status, name, work),
            Call::Publish(parent, stamp),
            Value::Certified(head, batch),
            Call::LearnRun(chosen, [0, 1]),
            Value::Closed(tip, receipts),
        ) = (offer, offered, publish, accepted, learn, closed)
        else {
            return Err(Failure::Invalid);
        };
        require(
            origin == prior
                && origin == parent
                && status.head == *origin
                && status.config == config
                && status.member == member
                && status.term == term
                && status.accepted.is_none()
                && !status.sealed()
                && name == stamp
                && *work == batch.work
                && head == chosen
                && chosen == tip
                && receipts
                    .iter()
                    .copied()
                    .eq(batch.outcomes.iter().map(|d| d.receipt)),
        )?;
        let addresses = inputs
            .iter()
            .map(service::staged::address)
            .collect::<Result<Vec<_>>>()?;
        require(*name == service::cut::name(config, term, CutMode::InlineSeal, &addresses)?)?;
        result.push((inputs.as_slice(), batch, head));
        prior = head;
    }
    Ok(result)
}

struct Builder {
    image: Image,
    ids: BTreeSet<u64>,
    keys: BTreeSet<u8>,
}

impl Builder {
    fn append(&mut self, inputs: &[tx::Input], batch: &Batch, tip: &Head) -> Result<()> {
        let anchor = &mut self.image.anchor;
        let addresses = inputs
            .iter()
            .map(service::staged::address)
            .collect::<Result<Vec<_>>>()?;
        let body = record::Body::prepare(anchor.config, &anchor.tip, inputs, &addresses, None)?;
        let record = body.bind(anchor, batch, tip)?;
        for Entry(id, start, len, ..) in &record.index.requests {
            if !self.ids.insert(*id) {
                return Err(Failure::Invalid);
            }
            self.image
                .bindings
                .push((*id, record.bytes[PAGE + start..PAGE + start + len].to_vec()));
        }
        if record.index.keys.iter().any(|key| !self.keys.insert(key.0)) {
            return Err(Failure::Invalid);
        }
        record.advance(anchor);
        self.image.records.push(record.bytes);
        Ok(())
    }
}
