//! Reuse the original coded data unchanged. Replace the locator with a direct entry.
use crate::{Result, codes, store, t019::gf};
use qoredb_goals::{
    canonical::sha256_hex,
    edge::{self, ENTRY, Grant, PAGES, VIEWS, bundle, family::Family},
    edge_space::WINDOW,
};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    os::unix::fs::FileExt,
    path::Path,
};

const NOTE: &[u8] = include_bytes!("../../../../../docs/research/edge-direct.md");

fn put(path: &Path, bytes: &[u8], create: bool) -> Result<()> {
    if create {
        store::put(path, bytes)?;
    }
    if fs::read(path)? != bytes {
        return Err("corrupt direct catalog or code symbol".into());
    }
    Ok(())
}

fn catalog(src: &Path, f: &Family) -> Result<Vec<u8>> {
    let original = fs::read(src.join("catalog.bin"))?;
    let tickets = fs::read(src.join("directory.bin"))?;
    if original.len() != VIEWS * ENTRY {
        return Err("invalid admission catalog".into());
    }
    let mut output = vec![0; WINDOW];
    for i in 0..VIEWS {
        let g = f.grant(i);
        let old = &original[i * ENTRY..(i + 1) * ENTRY];
        let (a, n) = edge::locate(g, old, true)?;
        let ticket = tickets.get(a..a + n).ok_or("incomplete ticket")?;
        output[i * ENTRY..(i + 1) * ENTRY].copy_from_slice(&bundle::fuse(g, old, ticket)?);
    }
    Ok(output)
}

fn challenges(g: Grant, entry: &[u8], page: usize, inner: &[u8]) -> Result<()> {
    let changed = Grant {
        epoch: g.epoch + 1,
        ..g
    };
    for current in [
        changed,
        Grant { revoked: true, ..g },
        Grant { tenant: 3, ..g },
        Grant { branch: 0, ..g },
    ] {
        if bundle::direct(g, current, entry, page, inner).is_ok() {
            return Err("stale disclosure".into());
        }
    }
    if bundle::direct(changed, changed, entry, page, inner).is_ok() {
        return Err("old binding in new epoch".into());
    }
    let mut forged = entry.to_vec();
    forged[0] ^= 1;
    if bundle::direct(g, g, &forged, page, inner).is_ok() {
        return Err("changed direct address".into());
    }
    for index in [16usize, 22, inner.len() - 1] {
        let mut damaged = inner.to_vec();
        damaged[index] ^= 1;
        if bundle::direct(g, g, entry, page, &damaged).is_ok() {
            return Err("changed direct recipe or proof".into());
        }
    }
    if bundle::direct(g, g, entry, (page + 1) % PAGES, inner).is_ok() {
        return Err("misaddressed direct page".into());
    }
    Ok(())
}

fn one(src: &Path, dst: &Path, name: &str, f: &Family, create: bool) -> Result<Value> {
    let index = catalog(src, f)?;
    // The receipt binds the logical index; grant cohorts occupy distinct pages.
    let pages = f
        .views
        .iter()
        .map(|v| v.cohort as usize + 1)
        .max()
        .ok_or("empty catalog")?;
    let mut physical = vec![0; WINDOW * pages];
    for i in 0..VIEWS {
        let at = WINDOW * f.grant(i).cohort as usize + i * ENTRY;
        physical[at..at + ENTRY].copy_from_slice(&index[i * ENTRY..(i + 1) * ENTRY]);
    }
    put(dst, &physical, create)?;
    let manifest = File::open(dst)?;
    let data = File::open(src.join("bundle.bin"))?;
    let mut opened = 0usize;
    let mut queries = 0;
    let mut results = vec![];
    for i in 0..VIEWS {
        let g = f.grant(i);
        let mut content = vec![];
        for page in 0..PAGES {
            let mut cold = [0u8; WINDOW];
            let base = WINDOW * g.cohort as usize;
            manifest.read_exact_at(&mut cold, base as u64)?;
            if cold != physical[base..base + WINDOW] {
                return Err("cold temporal page differs from the committed index".into());
            }
            let entry = &cold[i * ENTRY..(i + 1) * ENTRY];
            let a = bundle::hint(g, entry, page)?;
            let mut record = vec![0; a.width];
            data.read_exact_at(&mut record, (a.index * a.width) as u64)?;
            let inner = edge::strip(a.index, &record)?;
            let output = bundle::direct(g, g, entry, page, inner)?;
            if output != f.page(i, page) {
                return Err("direct temporal answer differs from original".into());
            }
            content.extend_from_slice(&output);
            challenges(g, entry, page, inner)?;
            queries += 1;
            opened += record.len();
        }
        if content != f.bodies[i] {
            return Err("incomplete direct version".into());
        }
        results.push(sha256_hex(&content));
    }
    Ok(
        json!({"placement":name,"index_sha256":sha256_hex(&index),"results":results,
        "queries":queries,"record_bytes":opened,"catalog_bytes":queries*WINDOW,
        "changed_grant":4*queries,"corrupt":6*queries}),
    )
}

fn point(
    root: &Path,
    shape: store::Shape,
    slot: usize,
    lost: usize,
    skip: usize,
) -> Result<(Vec<u8>, usize)> {
    let (node, row) = (slot / 16, slot % 16);
    if node != lost && node != skip {
        return Ok((store::read_symbol(root, shape, node, row)?, 1));
    }
    let other = if node == lost { skip } else { lost };
    let helpers = codes::survivors(node, other);
    let coefs = codes::point_coefs(node, other);
    let mut out = vec![0; shape.inner];
    for (&source, weight) in helpers.iter().zip(coefs) {
        if source == lost || source == skip {
            return Err("absent helper".into());
        }
        gf::xor_scaled(
            &mut out,
            &store::read_symbol(root, shape, source, row)?,
            weight,
        );
    }
    Ok((out, helpers.len()))
}

fn coded(data: &Path, root: &Path, create: bool) -> Result<Value> {
    let anchor = fs::read(root.join("One-4608.bin"))?;
    let stripe = store::build(store::DIRECTORY, std::slice::from_ref(&anchor))?;
    for node in 0..8 {
        let zone = store::zone(root, store::DIRECTORY, node);
        if create {
            fs::create_dir_all(&zone)?;
        }
        for row in 0..16 {
            let path = store::symbol_path(root, store::DIRECTORY, node, row);
            put(
                &path,
                &store::record(store::DIRECTORY, node, row, stripe.symbol(node, row)),
                create,
            )?;
        }
        if create {
            store::sync_dir(&zone)?;
        }
    }
    let old = data.join("repair");
    let f = Family::build("One")?;
    let mut totals = vec![];
    for lost in 0..8 {
        for skip in 0..8 {
            if lost == skip {
                continue;
            }
            let (index, meta) = point(root, store::DIRECTORY, 0, lost, skip)?;
            if index != anchor {
                return Err("coded index mismatch".into());
            }
            let mut reads = 0;
            for page in 0..PAGES {
                let (inner, packets) = point(&old, store::BUNDLE, page, lost, skip)?;
                reads += packets;
                for view in 0..VIEWS {
                    let g = f.grant(view);
                    let entry = &index[view * ENTRY..(view + 1) * ENTRY];
                    let a = bundle::hint(g, entry, page)?;
                    if a.index != page
                        || a.width != 4608
                        || bundle::direct(g, g, entry, page, &inner)? != f.page(view, page)
                    {
                        return Err("incorrect degraded direct read".into());
                    }
                }
            }
            totals.push(
                json!({"lost":lost,"skip":skip,"index_reads":meta,"data_reads":reads,
                "bytes":reads*4608+meta*4160,"answers":PAGES*VIEWS}),
            );
        }
    }
    Ok(json!(totals))
}

pub fn run(data: &Path, out: &Path, create: bool) -> Result<()> {
    let frozen = crate::frozen(data)?;
    for name in ["physical.out", "price.out", "covers.out", "repair.out"] {
        let digest = sha256_hex(&fs::read(data.join(name))?);
        if !std::str::from_utf8(NOTE)?.contains(&digest) {
            return Err(format!("changed diagnostic input {name}").into());
        }
    }
    if create {
        store::fresh(out)?;
    }
    let physical: Value = serde_json::from_slice(&fs::read(data.join("physical.out"))?)?;
    let mut rows = vec![];
    for row in physical["rows"].as_array().ok_or("missing placements")? {
        if row["kind"] != "Bundle" && row["kind"] != "ImageBundle" {
            continue;
        }
        let name = row["name"].as_str().ok_or("no name")?;
        let family = Family::build(row["family"].as_str().ok_or("no fixture")?)?;
        let src = data.join("physical").join(name);
        let dst = out.join(format!("{name}.bin"));
        if sha256_hex(&fs::read(src.join("bundle.bin"))?) != row["manifest"]["bundle.bin"] {
            return Err("changed physical records".into());
        }
        rows.push(one(&src, &dst, name, &family, create)?);
    }
    if rows.len() != 48 {
        return Err("wrong number of direct placements".into());
    }
    let matrix = coded(data, out, create)?;
    if create {
        store::sync_dir(out)?;
    }
    if fs::read_dir(out)?.count() != 49 {
        return Err("unexpected direct catalog layout".into());
    }
    let report = json!({"schema":"qoredb-edge/direct/v1","qualification_evidence":false,
        "plan_sha256":frozen.plan_sha256,"extension_sha256":sha256_hex(NOTE),
        "rows":rows,"pairs":matrix});
    if !create {
        let bytes = fs::read(data.join("direct.out"))?;
        if bytes != format!("{report}\n").as_bytes() {
            return Err("direct readings differ from record".into());
        }
        println!("{}", json!({"ok":true,"sha256":sha256_hex(&bytes)}));
    } else {
        println!("{report}");
    }
    Ok(())
}
