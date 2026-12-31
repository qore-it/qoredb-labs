//! Test-only page representation with one independently checked base.
mod bounds;
mod faults;
mod price;
mod recipe;
mod replay;

use super::{Blob, Error, Lane, Node, Result, Root, compact};
use crate::next::{INDEX_BANK_BYTES, StoreId, banks, disk::digest};
use std::collections::BTreeMap;
use std::fmt::Write;

const BAD: Error = Error::Corrupt("invalid Pleat dependency");
const LAST_AGE: u8 = 3;
const HOMES: u64 = u64::MAX / 3;
const PIN_BYTES: usize = 52;
type Media = BTreeMap<u64, Vec<u8>>;

struct Image {
    pin: Blob,
    node: Node,
    age: u8,
    base: Option<(Blob, Node)>,
}

impl Image {
    fn anchor(&self) -> (&Blob, &Node) {
        self.base
            .as_ref()
            .map_or((&self.pin, &self.node), |(pin, node)| (pin, node))
    }

    fn records(&self) -> impl Iterator<Item = &Blob> {
        std::iter::once(&self.pin).chain(self.base.iter().map(|(pin, _)| pin))
    }
}

fn put_pin(out: &mut Vec<u8>, pin: &Blob) -> Result<()> {
    pin.validate()?;
    out.extend(pin.revision.to_le_bytes());
    out.extend(pin.id.to_le_bytes());
    out.extend(u32::try_from(pin.bytes).map_err(|_| BAD)?.to_le_bytes());
    for pair in pin.digest.as_bytes().as_chunks::<2>().0 {
        let text = std::str::from_utf8(pair).map_err(|_| BAD)?;
        out.push(u8::from_str_radix(text, 16).map_err(|_| BAD)?);
    }
    Ok(())
}

fn take_pin(raw: &[u8]) -> Result<(Blob, &[u8])> {
    let (data, rest) = raw.split_at_checked(PIN_BYTES).ok_or(BAD)?;
    let mut digest = String::with_capacity(64);
    for b in &data[20..] {
        write!(digest, "{b:02x}").unwrap();
    }
    let pin = Blob {
        lane: Lane::Index,
        revision: u64::from_le_bytes(data[..8].try_into().unwrap()),
        id: u64::from_le_bytes(data[8..16].try_into().unwrap()),
        bytes: u64::from(u32::from_le_bytes(data[16..20].try_into().unwrap())),
        digest,
    };
    pin.validate()?;
    Ok((pin, rest))
}

fn frame(domain: StoreId, rev: u64, id: u64, body: Vec<u8>) -> Result<(Blob, Vec<u8>)> {
    let raw = banks::frame(domain, rev, id, body)?;
    let pin = Blob {
        lane: Lane::Index,
        id,
        revision: rev,
        bytes: raw.len() as u64,
        digest: digest(&raw),
    };
    pin.validate()?;
    Ok((pin, raw))
}

fn propose(
    domain: StoreId,
    pair: u64,
    rev: u64,
    node: &Node,
    prior: Option<&Image>,
) -> Result<(Blob, Vec<u8>)> {
    propose_at_age(domain, pair, rev, node, prior, None)
}

// None is Pleat's original greedy policy. A prescribed age changes
// the writer's choice only, never the anchor, allocator or decoder.
fn propose_at_age(
    domain: StoreId,
    pair: u64,
    rev: u64,
    node: &Node,
    prior: Option<&Image>,
    age: Option<u8>,
) -> Result<(Blob, Vec<u8>)> {
    if pair >= HOMES {
        return Err(Error::Limit("Pleat triple exhausted"));
    }
    let mut id = 3 * pair;
    let mut body = vec![0];
    body.extend(compact::encode(node)?);
    if let Some(old) = prior {
        if old.pin.id / 3 != pair || old.pin.revision >= rev {
            return Err(BAD);
        }
        let (base, source) = old.anchor();
        id = (id..id + 3)
            .find(|&i| i != base.id && i != old.pin.id)
            .ok_or(BAD)?;
        if old.age < LAST_AGE && source.level == node.level {
            let mut patch = vec![old.age + 1];
            put_pin(&mut patch, base)?;
            patch.extend(recipe::encode(source, node)?);
            if age.map_or(patch.len() < body.len(), |want| want == old.age + 1) {
                body = patch;
            }
        }
    }
    if age.is_some_and(|want| want != body[0]) {
        return Err(BAD);
    }
    frame(domain, rev, id, body)
}

fn fetch(media: &Media, domain: StoreId, pin: &Blob) -> Result<Vec<u8>> {
    pin.validate()?;
    if pin.lane != Lane::Index || pin.id / 3 >= HOMES || pin.bytes > INDEX_BANK_BYTES {
        return Err(BAD);
    }
    let bytes = media
        .get(&pin.id)
        .and_then(|v| v.get(..pin.bytes as usize))
        .ok_or(BAD)?;
    if digest(bytes) != pin.digest {
        return Err(BAD);
    }
    banks::unframe(domain, pin, bytes.to_vec())
}

// Only healthy readback may reuse the already verified immutable base.
// All selected reads, restart and fault probes use the cold path.
fn open(media: &Media, domain: StoreId, pin: &Blob, checked: Option<&Image>) -> Result<Image> {
    let raw = fetch(media, domain, pin)?;
    let (&age, rest) = raw.split_first().ok_or(BAD)?;
    let (node, base) = match age {
        0 => (compact::decode(rest)?, None),
        1..=LAST_AGE => {
            let (anchor, change) = take_pin(rest)?;
            if anchor.id == pin.id || anchor.id / 3 != pin.id / 3 || anchor.revision >= pin.revision
            {
                return Err(BAD);
            }
            let source = if let Some(prior) = checked {
                let (old, node) = prior.anchor();
                if *old != anchor || age != prior.age + 1 {
                    return Err(BAD);
                }
                node.clone()
            } else {
                let base = fetch(media, domain, &anchor)?;
                compact::decode(base.strip_prefix(&[0]).ok_or(BAD)?)?
            };
            let node = recipe::decode(&source, change)?;
            (node, Some((anchor, source)))
        }
        _ => return Err(BAD),
    };
    if node
        .children
        .iter()
        .any(|link| link.pin.revision > pin.revision)
    {
        return Err(BAD);
    }
    Ok(Image {
        pin: pin.clone(),
        node,
        age,
        base,
    })
}

fn overwrite(media: &mut Media, id: u64, bytes: &[u8]) {
    let slot = media.entry(id).or_default();
    slot.resize(slot.len().max(bytes.len()), 0);
    slot[..bytes.len()].copy_from_slice(bytes);
}
