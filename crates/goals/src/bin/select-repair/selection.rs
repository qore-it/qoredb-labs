use crate::{
    Result,
    inputs::{self, Fixture},
};
use qoredb_goals::{
    canonical::sha256_hex,
    edge::{self, PAGES},
    temporal::{
        self, Choice,
        index::{self, word},
    },
};
use serde_json::{Value, json};
use std::{fs, path::Path};

pub(super) fn admit(dir: &Path, f: &Fixture) -> Result<()> {
    let report: Value = serde_json::from_slice(&fs::read(dir.join("physical.out"))?)?;
    let matches: Vec<_> = report["rows"]
        .as_array()
        .ok_or("missing temporal admissions")?
        .iter()
        .filter(|r| r["layout"] == "Log" && r["shape"] == "Corrections")
        .collect();
    let [admission] = matches.as_slice() else {
        return Err("missing or repeated Corrections admission".into());
    };
    let manifest = &admission["files"]["manifest"];
    if manifest["records.bin"] != f.data_sha256
        || manifest["feed.bin"] != f.feed_sha256
        || manifest["anchor.bin"] != f.anchor_sha256
        || manifest["index.bin"] != f.index_sha256
        || admission["files"]["fence"]["anchor"] != json!(edge::digest(b"pinned", &[&f.anchor]))
        || f.index_pages != 3
        || f.plan_records_match
    {
        return Err("unadmitted temporal stripe".into());
    }
    Ok(())
}

pub(super) fn check(anchor: &[u8], material: &[Vec<Vec<u8>>; 2]) -> Result<Value> {
    let [data, aux] = material;
    if data.len() != 80 || aux.len() != 8 || anchor.len() != 640 {
        return Err("wrong selection inputs".into());
    }
    let feed = aux[3..].concat();
    let facts = index::decode(&feed)?;
    let table = index::make("Corrections", "Log", &facts)?;
    let identity = index::identity(&facts, "Corrections", "Log", 4);
    let root = anchor[32..64].try_into()?;
    if index::anchor(&table, &feed, root, identity, 4) != anchor || aux[..3].concat() != table.bytes
    {
        return Err("untrusted reconstructed directory".into());
    }
    let mut bands = vec![];
    for (slot, inner) in data.iter().enumerate() {
        let pos = inputs::physical(slot);
        let mut raw = edge::guard(pos, inner).to_vec();
        raw.extend_from_slice(inner);
        let opened = edge::temporal::open(&raw, &root, &identity, pos / PAGES, pos % PAGES)?;
        if opened
            .facts
            .iter()
            .any(|v| v.key != facts[0].key || v.band as usize != slot / 20)
        {
            return Err("crossed a coded branch".into());
        }
        if pos % PAGES == 1 {
            let mut versions = vec![];
            for &fact in &opened.facts {
                versions.push((fact, sha256_hex(&opened.payload(fact)?)));
            }
            bands.push(versions);
        }
    }
    let mut answers = vec![];
    let mut absent = 0;
    let key = &aux[0];
    for branch in 0..3u8 {
        let off = 8 + branch as usize * 8;
        let at = word(key, off) as usize;
        let n = word(key, off + 4) as usize;
        let rules = key[at..at + n * 16].as_chunks::<16>().0;
        for cut in [9u16, 10, 18] {
            for t in -1i64..=64 {
                let rule = rules
                    .iter()
                    .rev()
                    .find(|r| i64::from_le_bytes(r[..8].try_into().unwrap()) <= t)
                    .ok_or("missing event boundary")?;
                let band = if u32::from(cut) > 9 + word(rule, 8) {
                    branch as usize + 1
                } else {
                    0
                };
                if key[4 + band] as usize != 16 * band {
                    return Err("wrong recovered ordinal".into());
                }
                let found = bands[band]
                    .iter()
                    .filter(|(f, _)| f.position <= cut && f.effective <= t)
                    .max_by_key(|(f, _)| (f.effective, f.position));
                let expected =
                    temporal::reference(&facts, facts[0].key, branch, cut, Choice::Effective(t));
                if found.map(|v| v.0) != expected {
                    return Err("replay disagrees with selected version".into());
                }
                absent += usize::from(found.is_none());
                answers.push(found);
            }
        }
    }
    Ok(
        json!({"answers":answers.len(),"absent":absent,"authenticated":data.len(),
        "digest":sha256_hex(&serde_json::to_vec(&answers)?)}),
    )
}
