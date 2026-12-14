//! One aligned source packet plus a version-specific authenticated bridge.
use super::{
    Address, Files, GUARD, Grant, Hash, PAGES, Result, VIEWS, WINDOW, count, digest,
    family::Family, guard, page_len, wire::word,
};
use std::collections::BTreeMap;
pub(super) const KIND: u32 = 2;

struct Pivot {
    source: u32,
    page: usize,
    offset: usize,
    len: usize,
    prefix: usize,
}

fn pivot(f: &Family, view: usize, page: usize) -> Result<Pivot> {
    let mut candidates = vec![];
    let mut prefix = 0;
    for run in &f.views[view].windows[page] {
        let id = run.source;
        let mut start = run.start as usize;
        let end = start + run.len as usize;
        if f.sources[id as usize].len() == super::BYTES {
            while start < end {
                let offset = start % WINDOW;
                let len = (end - start).min(WINDOW - offset);
                candidates.push(Pivot {
                    source: id,
                    page: start / WINDOW,
                    offset,
                    len,
                    prefix,
                });
                start += len;
                prefix += len;
            }
        } else {
            prefix += run.len as usize;
        }
    }
    candidates
        .into_iter()
        .max_by_key(|p| p.len)
        .ok_or("no independently addressable source run".into())
}

fn tag(g: Grant, header: &[u8], bytes: &[u8], anchor: &[u8]) -> Hash {
    digest(b"result", &[&g.wire(), header, bytes, anchor])
}

pub fn build(f: &Family) -> Result<Files> {
    pack(f, false)
}

pub fn pack(f: &Family, aligned: bool) -> Result<Files> {
    let mut files = Files::new();
    let mut anchors = BTreeMap::new();
    for v in 0..VIEWS {
        let grant = f.grant(v);
        let mut directory = vec![];
        for page in 0..PAGES {
            let p = pivot(f, v, page)?;
            let key = (grant.cohort, p.source);
            let base = *anchors.entry(key).or_insert_with(|| {
                let pos = files.records.len() / (WINDOW + GUARD);
                for (page, chunk) in f.sources[p.source as usize].chunks(WINDOW).enumerate() {
                    let mut packet = [0; WINDOW];
                    packet[..chunk.len()].copy_from_slice(chunk);
                    files.records.extend_from_slice(&guard(pos + page, &packet));
                    files.records.extend_from_slice(&packet);
                }
                pos
            });
            let expected = f.page(v, page);
            let end = p.prefix + p.len;
            let mut head = [0u8; 32];
            for (dst, x) in head.as_chunks_mut::<4>().0.iter_mut().zip([
                v,
                page,
                base + p.page,
                p.offset,
                p.len,
                p.prefix,
                expected.len(),
                count(expected) as usize,
            ]) {
                *dst = (x as u32).to_le_bytes();
            }
            directory.extend_from_slice(&head);
            let start = (base + p.page) * (WINDOW + GUARD) + GUARD;
            let packet = &files.records[start..start + WINDOW];
            directory.extend_from_slice(&tag(grant, &head, expected, packet));
            directory.extend_from_slice(&expected[..p.prefix]);
            directory.extend_from_slice(&expected[end..]);
        }
        if aligned && files.directory.len() % WINDOW + directory.len() > WINDOW {
            files.finish();
        }
        files.locator(grant, KIND, &directory);
    }
    files.finish();
    Ok(files)
}

fn ticket(g: Grant, entry: &[u8], directory: &[u8], page: usize) -> Result<(Address, usize)> {
    g.check(entry, KIND, directory)?;
    page_len(page)?;
    let mut at = 0;
    let mut result = None;
    for i in 0..PAGES {
        let header = directory.get(at..at + 64).ok_or("short route")?;
        let index = word(header, 8) as usize;
        let n = word(header, 16) as usize;
        let total = word(header, 24) as usize;
        if word(header, 0) != g.version
            || word(header, 4) as usize != i
            || index >= PAGES * VIEWS
            || n == 0
            || word(header, 12) as usize + n > WINDOW
            || total != page_len(i)?
            || word(header, 20) as usize + n > total
        {
            return Err("bad route or coverage".into());
        }
        if i == page {
            result = Some((
                Address {
                    width: WINDOW + GUARD,
                    index,
                },
                at,
            ));
        }
        at += 64 + total - n;
    }
    if at != directory.len() {
        return Err("truncated or trailing bridge".into());
    }
    result.ok_or("absent route".into())
}

pub fn address(g: Grant, entry: &[u8], directory: &[u8], page: usize) -> Result<Address> {
    Ok(ticket(g, entry, directory, page)?.0)
}

pub fn read(
    g: Grant,
    entry: &[u8],
    directory: &[u8],
    page: usize,
    inner: &[u8],
) -> Result<Vec<u8>> {
    if inner.len() != WINDOW {
        return Err("incomplete base packet".into());
    }
    let (_, at) = ticket(g, entry, directory, page)?;
    let r = &directory[at..];
    let off = word(r, 12) as usize;
    let n = word(r, 16) as usize;
    let prefix = word(r, 20) as usize;
    let total = word(r, 24) as usize;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&r[64..64 + prefix]);
    out.extend_from_slice(&inner[off..off + n]);
    out.extend_from_slice(&r[64 + prefix..64 + total - n]);
    if tag(g, &r[..32], &out, inner) != r[32..64] || count(&out) as u32 != word(r, 28) {
        return Err("answer or posting changed".into());
    }
    Ok(out)
}
