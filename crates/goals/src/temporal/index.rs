//! Persist the entire replay order and either full or minimal switching directories.
use super::{Fact, KEYS, LAYOUTS, PAGE, Result, SHAPES, STARS, label, ordinal, switches};
use crate::{
    edge::{VIEWS, digest},
    select_space::Segment,
};
use std::collections::BTreeSet;

pub const FEED_PAGES: usize = 5;
pub const HEADER: usize = 128;
pub type Hash = [u8; 32];
pub fn word(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

pub fn feed(facts: &[Fact]) -> Vec<u8> {
    let mut out: Vec<_> = facts.iter().flat_map(|f| f.wire()).collect();
    out.resize(FEED_PAGES * PAGE, 0);
    out
}

pub fn decode(raw: &[u8]) -> Result<Vec<Fact>> {
    let n = STARS * VIEWS * 32;
    if raw.len() != FEED_PAGES * PAGE || raw[n..].iter().any(|&x| x != 0) {
        return Err("incomplete transaction feed".into());
    }
    let facts = raw[..n]
        .as_chunks::<32>()
        .0
        .iter()
        .map(|r| Fact::parse(r))
        .collect::<Result<Vec<_>>>()?;
    let mut seen = BTreeSet::new();
    for (index, v) in facts.iter().enumerate() {
        let key = index % KEYS;
        let band = index / (KEYS * VIEWS);
        let slot = index / KEYS % VIEWS;
        let prior = if slot > 0 {
            facts[index - KEYS].version
        } else if band == 0 {
            0
        } else {
            facts[8 * KEYS + key].version
        };
        if v.band as usize != band
            || v.slot() != slot
            || v.predecessor != prior
            || !seen.insert(v.version)
            || v.key != facts[key].key
            || key > 0 && v.key <= facts[key - 1].key
        {
            return Err("reordered, duplicate or partial transaction".into());
        }
    }
    Ok(facts)
}

pub fn identity(facts: &[Fact], shape: &str, layout: &str, epoch: u64) -> Hash {
    digest(
        b"temporal-policy",
        &[
            shape.as_bytes(),
            layout.as_bytes(),
            &epoch.to_le_bytes(),
            &feed(facts),
        ],
    )
}

pub fn regular(shape: &str, layout: &str, facts: &[Fact]) -> bool {
    facts.len() == VIEWS * STARS
        && facts.iter().enumerate().all(|(i, v)| {
            let key = i % KEYS;
            let band = i / KEYS / VIEWS;
            v.key as usize == key + 1
                && ordinal(shape, layout, key, band) == 4 * key + band
                && v.effective == 3 * i64::from(v.position)
                && !v.deleted
        })
}

pub struct Index {
    pub bytes: Vec<u8>,
    pub pointers: Vec<u8>,
    pub sizes: Vec<usize>,
    pub occupancy: Vec<usize>,
    pub longest: usize,
}

fn key_entry(s: &str, l: &str, facts: &[Fact], k: usize, longest: &mut usize) -> Result<Vec<u8>> {
    let mut record = vec![0; 32];
    record[..4].copy_from_slice(&facts[k].key.to_le_bytes());
    for b in 0..4 {
        record[4 + b] = ordinal(s, l, k, b) as u8;
    }
    if l == "Flat" {
        let mut versions: Vec<_> = facts.iter().skip(k).step_by(KEYS).copied().collect();
        versions.sort_by_key(|v| (v.effective, v.band, v.position));
        for v in versions {
            record.extend_from_slice(&v.wire());
            record.extend_from_slice(&(ordinal(s, l, k, v.band as usize) as u64).to_le_bytes());
            record.extend_from_slice(&(v.slot() as u64).to_le_bytes());
        }
        *longest = 36;
    } else {
        for branch in 0..3 {
            let steps = switches(facts, k, branch)?;
            *longest = (*longest).max(steps.len());
            let offset = 8 + branch * 8;
            let start = record.len() as u32;
            record[offset..offset + 4].copy_from_slice(&start.to_le_bytes());
            record[offset + 4..offset + 8].copy_from_slice(&(steps.len() as u32).to_le_bytes());
            for Segment { from, through } in steps {
                record.extend_from_slice(&from.to_le_bytes());
                record.extend_from_slice(&through.to_le_bytes());
                record.extend_from_slice(&[0; 4]);
            }
        }
    }
    Ok(record)
}

pub fn make(shape: &str, layout: &str, facts: &[Fact]) -> Result<Index> {
    if !SHAPES.contains(&shape)
        || !LAYOUTS.contains(&layout)
        || facts.len() != VIEWS * STARS
        || facts
            .iter()
            .enumerate()
            .any(|(i, v)| v.key != label(shape, i % KEYS))
    {
        return Err("outside admitted key set".into());
    }
    if layout == "Formula" && !regular(shape, layout, facts) {
        return Err("unverified arithmetic shortcut".into());
    }
    pack(facts, layout == "Formula", |k, longest| {
        key_entry(shape, layout, facts, k, longest)
    })
}

pub(super) fn pack(
    facts: &[Fact],
    formula: bool,
    mut encode: impl FnMut(usize, &mut usize) -> Result<Vec<u8>>,
) -> Result<Index> {
    let mut bytes = vec![];
    let mut pointers = vec![];
    let mut sizes = vec![];
    let mut occupancy = vec![];
    let mut longest = 0;
    if !formula {
        for (k, item) in facts.iter().take(KEYS).enumerate() {
            let data = encode(k, &mut longest)?;
            if data.len() > PAGE {
                return Err("entry crosses a page".into());
            }
            if bytes.len() % PAGE + data.len() > PAGE {
                bytes.resize(bytes.len().next_multiple_of(PAGE), 0);
            }
            if bytes.len() % PAGE == 0 {
                occupancy.push(0);
            }
            *occupancy.last_mut().unwrap() += 1;
            for x in [item.key, bytes.len() as u32, data.len() as u32, k as u32] {
                pointers.extend_from_slice(&x.to_le_bytes());
            }
            sizes.push(data.len());
            bytes.extend_from_slice(&data);
        }
        bytes.resize(bytes.len().next_multiple_of(PAGE), 0);
    }
    Ok(Index {
        bytes,
        pointers,
        sizes,
        occupancy,
        longest,
    })
}

pub fn anchor(index: &Index, feed: &[u8], root: Hash, identity: Hash, epoch: u64) -> Vec<u8> {
    let mut header = vec![0; HEADER];
    header[..8].copy_from_slice(b"SELECT24");
    header[8..16].copy_from_slice(&epoch.to_le_bytes());
    header[16..24].copy_from_slice(&(index.bytes.len() as u64).to_le_bytes());
    header[24..32].copy_from_slice(&7u64.to_le_bytes());
    header[32..64].copy_from_slice(&root);
    header[64..96].copy_from_slice(&identity);
    header.extend_from_slice(&index.pointers);
    for page in index.bytes.chunks(PAGE).chain(feed.chunks(PAGE)) {
        header.extend_from_slice(&digest(b"auxiliary", &[page]));
    }
    let bound = digest(b"temporal-coverage", &[&header[..96], &header[128..]]);
    header[96..128].copy_from_slice(&bound);
    header
}
