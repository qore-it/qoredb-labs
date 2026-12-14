use super::{
    Address, ENTRY, Files, Grant, Hash, PAGES, Result, VIEWS, count, digest,
    family::Family,
    guard, page_len,
    wire::{pair, put, word},
};
use crate::edge_space::{GUARD, HEADER, PATH, pool, validate};

pub(super) const KIND: u32 = 1;

fn encode(f: &Family, mask: usize, page: usize, width: usize) -> Result<Vec<u8>> {
    let (ranges, n) = pool(&f.views, mask, page);
    let mut data = vec![];
    let mut offsets = vec![];
    for r in &ranges {
        offsets.push(data.len());
        let src = f
            .sources
            .get(r.source as usize)
            .ok_or("unknown physical origin")?;
        data.extend_from_slice(
            src.get(r.start as usize..(r.start + r.len) as usize)
                .ok_or("short source")?,
        );
    }
    let entries = mask.count_ones() as usize;
    let start = HEADER + 8 * entries + 4 * n;
    let used = start + data.len();
    if GUARD + used + PATH > width {
        return Err("bundle exceeds physical slot".into());
    }
    let mut out = b"QEP1".to_vec();
    for v in [page, mask, entries, start, used, 0] {
        put(&mut out, v);
    }
    for v in 0..VIEWS {
        if mask >> v & 1 == 0 {
            continue;
        }
        let runs = &f.views[v].windows[page];
        let expected = f.page(v, page);
        for x in [v, runs.len(), expected.len(), count(expected) as usize] {
            put(&mut out, x);
        }
        for r in runs {
            let i = ranges
                .iter()
                .position(|s| {
                    s.source == r.source && s.start <= r.start && s.start + s.len >= r.start + r.len
                })
                .ok_or("missing range")?;
            put(&mut out, offsets[i] + (r.start - ranges[i].start) as usize);
            put(&mut out, r.len as usize);
        }
    }
    out.extend_from_slice(&data);
    out.resize(width - GUARD - PATH, 0);
    Ok(out)
}

fn leaf(page: usize, body: &[u8]) -> Hash {
    digest(b"page", &[&(page as u32).to_le_bytes(), body])
}

fn pair_hash(left: &Hash, right: &Hash) -> Hash {
    digest(b"pair", &[left, right])
}

fn seal_group(files: &mut Files, mut bodies: Vec<Vec<u8>>) -> Hash {
    let mut tree: Vec<_> = (0..32)
        .map(|i| leaf(i, bodies.get(i).map_or(&[], Vec::as_slice)))
        .collect();
    for level in 0..5 {
        for (page, body) in bodies.iter_mut().enumerate() {
            body.extend_from_slice(&tree[(page >> level) ^ 1]);
        }
        tree = tree
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[a, b]| pair_hash(a, b))
            .collect();
    }
    for body in bodies {
        let index = files.records.len() / (body.len() + GUARD);
        files.records.extend_from_slice(&guard(index, &body));
        files.records.extend_from_slice(&body);
    }
    tree[0]
}

pub fn build(f: &Family, masks: &[usize], width: usize) -> Result<Files> {
    validate(&f.views)?;
    if f.views.len() != VIEWS || !(GUARD + PATH + HEADER..=65535).contains(&width) {
        return Err("invalid bundle geometry".into());
    }
    let mut files = Files::new();
    let mut seen = 0;
    for (group, &mask) in masks.iter().enumerate() {
        if mask == 0 || mask >= 1 << VIEWS || mask & seen != 0 {
            return Err("invalid or repeated membership".into());
        }
        seen |= mask;
        let cohort = f.views[mask.trailing_zeros() as usize].cohort;
        if f.views
            .iter()
            .enumerate()
            .any(|(i, v)| v.windows.len() != PAGES || (mask >> i & 1 != 0 && v.cohort != cohort))
        {
            return Err("incompatible disclosure cohort or incomplete view".into());
        }
        let bodies = (0..PAGES)
            .map(|page| encode(f, mask, page, width))
            .collect::<Result<_>>()?;
        let root = seal_group(&mut files, bodies);
        for view in 0..VIEWS {
            if mask >> view & 1 == 0 {
                continue;
            }
            let mut ticket = [0u8; ENTRY];
            for (dst, x) in ticket[..32].as_chunks_mut::<4>().0.iter_mut().zip([
                group,
                width,
                mask,
                view,
                cohort as usize,
                PAGES,
                0,
                0,
            ]) {
                *dst = (x as u32).to_le_bytes();
            }
            ticket[32..].copy_from_slice(&root);
            files.locator(f.grant(view), KIND, &ticket);
        }
    }
    if seen + 1 != 1 << VIEWS {
        return Err("missing version".into());
    }
    files.finish();
    Ok(files)
}

pub fn address(g: Grant, entry: &[u8], ticket: &[u8], page: usize) -> Result<Address> {
    g.check(entry, KIND, ticket)?;
    hint(g, ticket, page)
}

/// Only a routing hint until the data and release scope have been checked.
pub fn hint(g: Grant, ticket: &[u8], page: usize) -> Result<Address> {
    page_len(page)?;
    if g.revoked
        || ticket.len() != ENTRY
        || word(ticket, 12) != g.version
        || word(ticket, 16) != g.cohort
        || word(ticket, 20) as usize != PAGES
        || g.version >= VIEWS as u32
        || word(ticket, 8) >= 1 << VIEWS
        || word(ticket, 8) >> g.version & 1 == 0
    {
        return Err("bad bundle ticket".into());
    }
    let width = word(ticket, 4) as usize;
    let index = word(ticket, 0) as usize * PAGES + page;
    if index >= PAGES * VIEWS || !(GUARD + HEADER + PATH..=65535).contains(&width) {
        return Err("invalid slot address".into());
    }
    Ok(Address { width, index })
}

pub fn read(g: Grant, entry: &[u8], ticket: &[u8], page: usize, inner: &[u8]) -> Result<Vec<u8>> {
    let loc = address(g, entry, ticket, page)?;
    let (body, hash) = reconstruct(loc, page, inner)?;
    if hash != ticket[32..] {
        return Err("wrong bundle root".into());
    }
    decode(body, page, g.version as usize, word(ticket, 8) as usize)
}

pub(super) fn reconstruct(loc: Address, page: usize, inner: &[u8]) -> Result<(&[u8], Hash)> {
    if inner.len() + GUARD != loc.width {
        return Err("short bundle".into());
    }
    let (body, path) = inner.split_at(inner.len() - PATH);
    let mut hash = leaf(page, body);
    for (d, sibling) in path.as_chunks::<32>().0.iter().enumerate() {
        hash = if page >> d & 1 == 0 {
            pair_hash(&hash, sibling)
        } else {
            pair_hash(sibling, &hash)
        };
    }
    Ok((body, hash))
}

pub fn fuse(g: Grant, entry: &[u8], ticket: &[u8]) -> Result<[u8; ENTRY]> {
    address(g, entry, ticket, 0)?;
    let mut out = [0; ENTRY];
    out[..32].copy_from_slice(&ticket[..32]);
    out[32..].copy_from_slice(&digest(b"direct", &[&g.wire(), ticket]));
    Ok(out)
}

pub fn direct(
    selected: Grant,
    current: Grant,
    entry: &[u8],
    page: usize,
    inner: &[u8],
) -> Result<Vec<u8>> {
    if current != selected || current.revoked {
        return Err("scope changed before release".into());
    }
    let (body, hash) = reconstruct(hint(selected, entry, page)?, page, inner)?;
    let mut ticket = [0; ENTRY];
    ticket[..32].copy_from_slice(&entry[..32]);
    ticket[32..].copy_from_slice(&hash);
    if digest(b"direct", &[&current.wire(), &ticket]) != entry[32..] {
        return Err("untrusted route or page".into());
    }
    decode(
        body,
        page,
        current.version as usize,
        word(entry, 8) as usize,
    )
}

pub(super) fn decode(body: &[u8], page: usize, view: usize, mask: usize) -> Result<Vec<u8>> {
    let page_size = page_len(page)?;
    let count_views = pair(body, 8);
    let start = pair(body, 10);
    let used = pair(body, 12);
    if &body[..4] != b"QEP1"
        || pair(body, 4) != page
        || pair(body, 6) != mask
        || pair(body, 14) != 0
        || count_views != mask.count_ones() as usize
        || start < HEADER
        || start > used
        || used > body.len()
        || body[used..].iter().any(|&x| x != 0)
    {
        return Err("invalid bundle header".into());
    }
    let mut at = HEADER;
    let mut result = None;
    for v in 0..VIEWS {
        if mask >> v & 1 == 0 {
            continue;
        }
        if at + 8 > start || pair(body, at) != v || pair(body, at + 4) != page_size {
            return Err("misordered view".into());
        }
        let n = pair(body, at + 2);
        let posting = pair(body, at + 6);
        at += 8;
        if !(1..=32).contains(&n) || at + 4 * n > start {
            return Err("invalid recipe length".into());
        }
        let mut total = 0;
        let mut out = Vec::new();
        for _ in 0..n {
            let offset = start + pair(body, at);
            let len = pair(body, at + 2);
            at += 4;
            total += len;
            if len == 0 || offset + len > used || total > page_size {
                return Err("out-of-pool fragment".into());
            }
            if v == view {
                out.extend_from_slice(&body[offset..offset + len]);
            }
        }
        if total != page_size {
            return Err("incomplete answer".into());
        }
        if v == view {
            if count(&out) as usize != posting {
                return Err("posting mismatch".into());
            }
            result = Some(out);
        }
    }
    if at != start {
        return Err("trailing recipes".into());
    }
    result.ok_or("uncovered view".into())
}
