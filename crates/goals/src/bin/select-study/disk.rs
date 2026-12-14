use super::*;
use qoredb_goals::temporal::PAGE;
use std::{fs::File, io::Write};

pub fn put(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = File::create_new(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}

pub fn place(
    dir: &Path,
    shape: &str,
    layout: &str,
    facts: &[Fact],
    create: bool,
) -> Result<(Value, Fence)> {
    let feed = index::feed(facts);
    if index::decode(&feed)? != facts {
        return Err("feed did not round trip".into());
    }
    let table = index::make(shape, layout, facts)?;
    let id = index::identity(facts, shape, layout, 4);
    let run = edge::temporal::seal(shape, layout, facts, &id)?;
    let anchor = index::anchor(&table, &feed, run.root, id, 4);
    store(dir, create, &table, &feed, &run, &anchor)
}

pub(super) fn store(
    dir: &Path,
    create: bool,
    table: &index::Index,
    feed: &[u8],
    run: &edge::temporal::Material,
    anchor: &[u8],
) -> Result<(Value, Fence)> {
    let fence = Fence::allowed(edge::digest(b"pinned", &[anchor]));
    if create {
        fs::create_dir(dir)?;
    }
    let mut hashes = serde_json::Map::new();
    for (file, data) in [
        ("feed.bin", feed),
        ("records.bin", run.records.as_slice()),
        ("index.bin", &table.bytes),
        ("anchor.bin", anchor),
    ] {
        let p = dir.join(file);
        if create {
            put(&p, data)?;
        }
        let bytes = fs::read(&p)?;
        if bytes != data {
            return Err(format!("untrusted {} {file}", dir.display()).into());
        }
        hashes.insert(file.into(), json!(sha256_hex(&bytes)));
    }
    if create {
        File::open(dir)?.sync_all()?;
    }
    if fs::read_dir(dir)?.count() != 4 {
        return Err("wrong serving files".into());
    }
    let report = json!({"manifest":hashes,"anchor":anchor.len(),"replay":feed.len(),"records":run.records.len(),
        "index":table.bytes.len(),"sizes":table.sizes,"occupancy":table.occupancy,"longest":table.longest,
        "key_bytes":table.sizes.iter().sum::<usize>(),"body_pages":run.records.len()/edge::canopy::WIDTH,
        "auxiliary_pages":(table.bytes.len()+feed.len())/PAGE,"bodies":run.commitment,"fence":fence});
    Ok((report, fence))
}
