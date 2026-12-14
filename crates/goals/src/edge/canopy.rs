//! A bounded, immutable One run with an arithmetic address and a scoped root.
use super::{
    Address, Grant, Hash, PAGES, Result, VIEWS, bundle, digest, family::Family, guard, strip,
};
use crate::edge_space::GUARD;

pub const DEPTH: usize = 6;
pub const STARS: usize = 1 << DEPTH;
pub const WIDTH: usize = 5120;
const LOCAL: usize = WIDTH - DEPTH * 32;
const MASK: usize = (1 << VIEWS) - 1;

pub fn grant(ordinal: usize, view: usize) -> Grant {
    let mut g = Grant::fixture(view, 0);
    g.object += ordinal as u32;
    g.order += (VIEWS * ordinal) as u32;
    g
}

fn leaf(ordinal: usize, root: &Hash) -> Hash {
    let contexts: [u8; 32 * VIEWS] = std::array::from_fn(|i| grant(ordinal, i / 32).wire()[i % 32]);
    digest(b"star", &[&(ordinal as u64).to_le_bytes(), &contexts, root])
}

fn join(a: &Hash, b: &Hash) -> Hash {
    digest(b"run", &[a, b])
}

fn catalog(root: Hash) -> [u8; 64] {
    let mut out = [0u8; 64];
    for (dst, v) in out[..32].as_chunks_mut::<4>().0.iter_mut().zip([
        23u32,
        3,
        STARS as u32,
        PAGES as u32,
        WIDTH as u32,
        DEPTH as u32,
        0,
        VIEWS as u32,
    ]) {
        *dst = v.to_le_bytes();
    }
    let bound = digest(b"run-header", &[&out[..32], &root]);
    out[32..].copy_from_slice(&bound);
    out
}

pub fn family(i: usize) -> Result<Family> {
    Family::seeded("One", 23 + i as u64)
}

pub fn seal() -> Result<([u8; 64], Vec<u8>)> {
    let mut roots = vec![];
    let mut prior = vec![];
    for i in 0..STARS {
        let f = family(i)?;
        let files = bundle::build(&f, &[MASK], LOCAL)?;
        let mut root = [0; 32];
        root.copy_from_slice(&files.directory[32..64]);
        roots.push(leaf(i, &root));
        for (page, record) in files.records.as_chunks::<LOCAL>().0.iter().enumerate() {
            let inner = strip(page, record)?;
            let (body, check) = bundle::reconstruct(
                Address {
                    width: LOCAL,
                    index: page,
                },
                page,
                inner,
            )?;
            if check != root {
                return Err("changed local root".into());
            }
            for v in 0..VIEWS {
                if bundle::decode(body, page, v, MASK)? != f.page(v, page) {
                    return Err("wrong historical cut".into());
                }
            }
            prior.push(inner.to_vec());
        }
    }
    for level in 0..DEPTH {
        for (i, records) in prior.as_chunks_mut::<PAGES>().0.iter_mut().enumerate() {
            for record in records {
                record.extend_from_slice(&roots[(i >> level) ^ 1]);
            }
        }
        roots = roots
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[a, b]| join(a, b))
            .collect();
    }
    let mut output = Vec::with_capacity(STARS * PAGES * WIDTH);
    for (position, record) in prior.into_iter().enumerate() {
        output.extend_from_slice(&guard(position, &record));
        output.extend_from_slice(&record);
    }
    Ok((catalog(roots[0]), output))
}

pub fn read(
    index: &[u8],
    ordinal: usize,
    page: usize,
    selected: Grant,
    current: Grant,
    record: &[u8],
) -> Result<Vec<u8>> {
    let v = selected.version as usize;
    if ordinal >= STARS
        || page >= PAGES
        || v >= VIEWS
        || current != selected
        || current != grant(ordinal, v)
        || record.len() != WIDTH
    {
        return Err("expired selection or invalid run geometry".into());
    }
    let pos = ordinal * PAGES + page;
    let (local, path) = strip(pos, record)?.split_at(LOCAL - GUARD);
    let (body, group) = bundle::reconstruct(
        Address {
            width: LOCAL,
            index: page,
        },
        page,
        local,
    )?;
    let mut h = leaf(ordinal, &group);
    for (level, sibling) in path.as_chunks::<32>().0.iter().enumerate() {
        h = if ordinal >> level & 1 == 0 {
            join(&h, sibling)
        } else {
            join(sibling, &h)
        };
    }
    if catalog(h) != index {
        return Err("record not covered by selected root".into());
    }
    bundle::decode(body, page, v, MASK)
}
