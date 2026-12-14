use super::{Placement, Result};
use qoredb_goals::{
    canonical::{digest_of, sha256_hex},
    edge::{self, ENTRY, PAGES, VIEWS, family::Family},
    edge_space::{GUARD, WINDOW},
};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Write,
    os::unix::fs::FileExt,
    path::Path,
};

fn locator_records(directory: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    for (i, p) in directory.as_chunks::<WINDOW>().0.iter().enumerate() {
        out.extend_from_slice(&edge::guard(i, p));
        out.extend_from_slice(p);
    }
    out
}

fn read(file: &File, index: usize, width: usize) -> Result<Vec<u8>> {
    let mut bytes = vec![0; width];
    file.read_exact_at(&mut bytes, (width * index) as u64)?;
    Ok(bytes)
}

fn disk_ticket(file: &File, at: usize, n: usize) -> Result<(Vec<u8>, usize)> {
    let mut data = vec![];
    let first = at / WINDOW;
    let last = (at + n).div_ceil(WINDOW);
    for i in first..last {
        let guarded = read(file, i, WINDOW + GUARD)?;
        data.extend_from_slice(edge::strip(i, &guarded)?);
    }
    let offset = at % WINDOW;
    Ok((data[offset..offset + n].to_vec(), last - first))
}

fn persist(dir: &Path, p: &Placement, create: bool) -> Result<Value> {
    let files = &p.bytes;
    let routes = locator_records(&files.directory);
    let mut entries = serde_json::Map::new();
    if create {
        fs::create_dir(dir)?;
    }
    for (name, source) in [
        ("bundle.bin", &files.records),
        ("catalog.bin", &files.catalog),
        ("directory.bin", &files.directory),
        ("routes.bin", &routes),
    ] {
        let path = dir.join(name);
        if create {
            let mut file = File::create_new(&path)?;
            file.write_all(source)?;
            file.sync_all()?;
        }
        let stored = fs::read(path)?;
        if stored != *source {
            return Err(format!("{}: changed {name}", p.name).into());
        }
        entries.insert(name.into(), json!(sha256_hex(&stored)));
    }
    if create {
        File::open(dir)?.sync_all()?;
    }
    if fs::read_dir(dir)?.count() != 4 {
        return Err("unexpected physical file".into());
    }
    Ok(Value::Object(entries))
}

pub(super) fn case(root: &Path, f: &Family, p: &Placement, create: bool) -> Result<Value> {
    let dir = root.join(&p.name);
    let manifest = persist(&dir, p, create)?;
    let data = File::open(dir.join("bundle.bin"))?;
    let routes = File::open(dir.join("routes.bin"))?;
    let catalog = fs::read(dir.join("catalog.bin"))?;
    let is_bundle = !p.masks.is_empty();
    let mut facts = vec![];
    let mut cold = 0;
    let mut total = 0;
    let mut misses = 0;
    let mut unaligned = 0;
    for v in 0..VIEWS {
        let g = f.grant(v);
        let entry = &catalog[v * ENTRY..(v + 1) * ENTRY];
        let (at, n) = edge::locate(g, entry, is_bundle)?;
        let (resident, records) = disk_ticket(&routes, at, n)?;
        let mut content = vec![];
        let mut postings = vec![];
        let mut addresses = vec![];
        for page in 0..PAGES {
            let mut output = vec![];
            for cached in [false, true] {
                let ticket = if cached {
                    resident.clone()
                } else {
                    let (ticket, count) = disk_ticket(&routes, at, n)?;
                    cold += count;
                    ticket
                };
                let loc = edge::address(is_bundle, g, entry, &ticket, page)?;
                if loc.width != p.width {
                    return Err("incorrect address width".into());
                }
                let record = read(&data, loc.index, p.width)?;
                let bytes = edge::answer(is_bundle, g, entry, &ticket, page, &record)?;
                if bytes != f.page(v, page) || cached && output != bytes {
                    return Err("body or visibility mismatch".into());
                }
                if cached {
                    addresses.push(loc.index);
                }
                output = bytes;
                total += 1;
            }
            let count = edge::count(&output);
            misses += usize::from(count == 0);
            postings.push(count);
            content.extend_from_slice(&output);
        }
        let scan = content.windows(3).filter(|s| *s == b"aba").count();
        let separated = postings.iter().map(|&c| c as usize).sum::<usize>();
        let cross = (1..PAGES)
            .map(|i| edge::count(&content[i * WINDOW - 2..i * WINDOW + 2]) as usize)
            .sum::<usize>();
        if content != f.bodies[v] || scan != separated + cross {
            return Err("range coverage disagreement".into());
        }
        unaligned += cross;
        facts.push(json!({"view":v,"cohort":g.cohort,"index_start":at,"index_len":n,"cold_records":records,
            "body_sha256":sha256_hex(&content),"page1_sha256":sha256_hex(f.page(v,1)),
            "address_sha256":digest_of(&addresses)?,"page_counts":postings,"cross":cross,"all_matches":scan}));
    }
    let records = p.bytes.records.len() / p.width;
    Ok(
        json!({"family":p.family,"kind":p.kind,"name":p.name,"masks":p.masks,"width":p.width,
        "records":records,"locator_records":p.bytes.directory.len()/WINDOW,"data_bytes":p.bytes.records.len(),
        "catalog_bytes":catalog.len(),"reads":total,"data_read_bytes":total*p.width,"cold_route_reads":cold,
        "cold_route_bytes":cold*(WINDOW+GUARD),"empty_pages":misses,"crossings":unaligned,"manifest":manifest,"views":facts}),
    )
}
