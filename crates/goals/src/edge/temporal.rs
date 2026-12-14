//! An authenticated local time table in the spare space of a depth-six record.
use super::{
    Address, GUARD, Hash, PAGES, VIEWS, bundle,
    canopy::{DEPTH, WIDTH},
    digest, guard, strip,
};
use crate::temporal::{Fact, KEYS, Result, STARS, ordinal, source};

pub const TABLE: usize = 352;
const LOCAL: usize = WIDTH - DEPTH * 32 - TABLE;
const MASK: usize = (1 << VIEWS) - 1;

fn table(facts: &[Fact], key: usize, band: usize, ord: usize, identity: &Hash) -> [u8; TABLE] {
    let mut bytes = [0; TABLE];
    bytes[..32].copy_from_slice(identity);
    for (dst, x) in bytes[32..64]
        .as_chunks_mut::<8>()
        .0
        .iter_mut()
        .zip([key, band, ord, VIEWS])
    {
        *dst = (x as u64).to_le_bytes();
    }
    for i in 0..VIEWS {
        bytes[64 + 32 * i..96 + 32 * i]
            .copy_from_slice(&facts[(band * VIEWS + i) * KEYS + key].wire());
    }
    bytes
}

fn leaf(table: &[u8], bundle: &Hash) -> Hash {
    digest(b"select-band", &[table, bundle])
}
fn pair(a: &Hash, b: &Hash) -> Hash {
    digest(b"select-pair", &[a, b])
}

pub struct Material {
    pub records: Vec<u8>,
    pub root: Hash,
    pub commitment: Hash,
}

pub fn seal(shape: &str, layout: &str, facts: &[Fact], identity: &Hash) -> Result<Material> {
    if facts.len() != VIEWS * STARS {
        return Err("incomplete temporal run".into());
    }
    let mut roots = [[0u8; 32]; STARS];
    let mut logical = vec![];
    let mut records = vec![0; WIDTH * PAGES * STARS];
    for key in 0..KEYS {
        for band in 0..4 {
            let ord = ordinal(shape, layout, key, band);
            let local = table(facts, key, band, ord, identity);
            let family = source(shape, key, band)?;
            for body in &family.bodies {
                logical.extend_from_slice(&digest(b"version-body", &[body]));
            }
            let data = bundle::build(&family, &[MASK], LOCAL)?;
            let mut group = [0; 32];
            group.copy_from_slice(&data.directory[32..64]);
            roots[ord] = leaf(&local, &group);
            for (j, record) in data.records.as_chunks::<LOCAL>().0.iter().enumerate() {
                let inner = strip(j, record)?;
                let (body, actual) = bundle::reconstruct(
                    Address {
                        index: j,
                        width: LOCAL,
                    },
                    j,
                    inner,
                )?;
                if actual != group {
                    return Err("wrong underlying root".into());
                }
                for v in 0..VIEWS {
                    if bundle::decode(body, j, v, MASK)? != family.page(v, j) {
                        return Err("incorrect sealed body".into());
                    }
                }
                let at = (ord * PAGES + j) * WIDTH + GUARD;
                records[at..at + TABLE].copy_from_slice(&local);
                records[at + TABLE..at + TABLE + inner.len()].copy_from_slice(inner);
            }
        }
    }
    for level in 0..DEPTH {
        for i in 0..STARS {
            let sibling = &roots[(i >> level) ^ 1];
            for j in 0..PAGES {
                let at = (i * PAGES + j + 1) * WIDTH - 32 * (DEPTH - level);
                records[at..at + 32].copy_from_slice(sibling);
            }
        }
        for i in 0..STARS >> (level + 1) {
            roots[i] = pair(&roots[2 * i], &roots[2 * i + 1]);
        }
    }
    for (pos, record) in records.as_chunks_mut::<WIDTH>().0.iter_mut().enumerate() {
        let (head, inner) = record.split_at_mut(GUARD);
        head.copy_from_slice(&guard(pos, inner));
    }
    Ok(Material {
        root: roots[0],
        records,
        commitment: digest(b"ordered-version-bodies", &[&logical]),
    })
}

pub struct Opened<'a> {
    pub facts: Vec<Fact>,
    body: &'a [u8],
    page: usize,
}

impl Opened<'_> {
    pub fn payload(&self, fact: Fact) -> Result<Vec<u8>> {
        if fact.deleted || self.facts.get(fact.slot()) != Some(&fact) {
            return Err("not a live version in this band".into());
        }
        bundle::decode(self.body, self.page, fact.slot(), MASK)
    }
}

pub fn open<'a>(
    bytes: &'a [u8],
    root: &Hash,
    id: &Hash,
    ordinal: usize,
    page: usize,
) -> Result<Opened<'a>> {
    if ordinal >= STARS || page >= PAGES || bytes.len() != WIDTH {
        return Err("bad temporal coordinate".into());
    }
    let (local, rest) = strip(ordinal * PAGES + page, bytes)?.split_at(TABLE);
    let (inner, path) = rest.split_at(LOCAL - GUARD);
    let (body, prior) = bundle::reconstruct(
        Address {
            index: page,
            width: LOCAL,
        },
        page,
        inner,
    )?;
    let mut h = leaf(local, &prior);
    for (i, other) in path.as_chunks::<32>().0.iter().enumerate() {
        h = if ordinal >> i & 1 == 0 {
            pair(&h, other)
        } else {
            pair(other, &h)
        };
    }
    if h != *root
        || &local[..32] != id
        || local[48..56] != (ordinal as u64).to_le_bytes()
        || local[56..64] != (VIEWS as u64).to_le_bytes()
    {
        return Err("record not in the selected run".into());
    }
    let facts = local[64..]
        .as_chunks::<32>()
        .0
        .iter()
        .map(|b| Fact::parse(b))
        .collect::<Result<Vec<_>>>()?;
    if facts
        .iter()
        .enumerate()
        .any(|(i, r)| r.slot() != i || r.key != facts[0].key || r.band != facts[0].band)
    {
        return Err("incomplete temporal band".into());
    }
    Ok(Opened { facts, body, page })
}
