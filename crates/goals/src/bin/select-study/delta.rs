use super::*;
use qoredb_goals::temporal::{
    Choice,
    compact::{self, CODECS, Codec, WIDTHS},
    reader::{Query, State},
};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

fn probes(path: &Path, shape: &str, codec: Codec, facts: &[Fact], fence: Fence) -> Result<Value> {
    let mut cold = Reader::new(path, codec.name(), fence.anchor, false)?;
    let mut hot = Reader::new(path, codec.name(), fence.anchor, true)?;
    let mut stream = Sha256::new();
    let mut counts = [0u64; 3];
    let mut events = 0;
    let mut gaps = 0;
    for k in 0..KEYS {
        let mut bytes = Vec::new();
        for band in 0..4 {
            let family = temporal::source(shape, k, band)?;
            for slot in 0..9 {
                bytes.push(family.page(slot, 1).to_vec());
            }
        }
        let versions: Vec<_> = facts.iter().skip(k).step_by(KEYS).copied().collect();
        let key = versions[0].key;
        for branch in 0..3 {
            let times: BTreeSet<_> = versions
                .iter()
                .filter(|v| v.visible(branch, 18))
                .map(|v| v.effective)
                .collect();
            let mut probes = BTreeSet::from([i64::MIN, i64::MAX]);
            for &t in &times {
                probes.extend([t - 1, t, t + 1]);
            }
            events += times.len();
            gaps += probes.len() - times.len() - 2;
            for cut in 0..=18 {
                for &t in &probes {
                    let choice = Choice::Effective(t);
                    let q = Query {
                        branch,
                        cut,
                        choice,
                        key,
                        page: 1,
                    };
                    let expected = temporal::reference(&versions, key, branch, cut, choice);
                    let (slot, status, body) = match expected {
                        None => (0, State::NeverExisted, None),
                        Some(f) if f.deleted => (1, State::Deleted, None),
                        Some(f) => (2, State::Live, Some(&bytes[f.band as usize * 9 + f.slot()])),
                    };
                    counts[slot] += 1;
                    for r in [&mut cold, &mut hot] {
                        let a = r.point(q, fence, fence)?;
                        if a.query != q
                            || a.anchor != fence.anchor
                            || a.state != status
                            || a.selected != expected
                            || a.payload.as_ref() != body
                        {
                            return Err("compact ordinal, time, identity or body changed".into());
                        }
                    }
                    stream.update(t.to_le_bytes());
                    stream.update(expected.map_or([0; 32], Fact::wire));
                }
            }
        }
    }
    let n = counts.iter().sum::<u64>();
    if hot.meter.auxiliary != 0
        || cold.meter.auxiliary != n
        || cold.meter.data != n
        || hot.meter.data != n
        || hot.meter.feed + cold.meter.feed != 0
    {
        return Err("unpriced compact probe".into());
    }
    Ok(
        json!({"events":events,"gaps":gaps,"extremes":96,"probes":n,"absent":counts[0],"deleted":counts[1],
        "live":counts[2],"hot":hot.meter,"cold":cold.meter,"answers":sha256_hex(&stream.finalize())}),
    )
}

pub(super) fn validate(
    dir: &Path,
    shape: &str,
    codec: Codec,
    w: usize,
    admitted: index::Hash,
) -> Result<()> {
    let anchor = fs::read(dir.join("anchor.bin"))?;
    let feed = fs::read(dir.join("feed.bin"))?;
    let facts = index::decode(&feed)?;
    let table = compact::make(&facts, shape, codec, w)?;
    let id = index::identity(&facts, shape, "Log", 4);
    let root = anchor.get(32..64).ok_or("short root")?.try_into()?;
    if edge::digest(b"pinned", &[&anchor]) != admitted
        || compact::anchor(&table, &feed, root, id, codec, w) != anchor
        || fs::read(dir.join("index.bin"))? != table.bytes
        || compact::resident(&anchor, &table.bytes)?.len() != table.sizes.iter().sum::<usize>()
    {
        return Err("incomplete compact mapping".into());
    }
    let records = fs::read(dir.join("records.bin"))?;
    let (pages, unused) = records.as_chunks::<{ edge::canopy::WIDTH }>();
    if !unused.is_empty() || pages.len() != temporal::STARS * edge::PAGES {
        return Err("short compact run".into());
    }
    for (i, bytes) in pages.iter().enumerate() {
        let ord = i / edge::PAGES;
        let page = i % edge::PAGES;
        let opened = edge::temporal::open(bytes, &root, &id, ord, page)?;
        for f in opened.facts {
            let k = facts[..KEYS]
                .binary_search_by_key(&f.key, |v| v.key)
                .map_err(|_| "unknown key")?;
            if f != facts[(f.band as usize * 9 + f.slot()) * KEYS + k]
                || temporal::ordinal(shape, "Log", k, f.band.into()) != ord
            {
                return Err("incorrect version under compact root".into());
            }
        }
    }
    Ok(())
}

pub(super) fn exercise(data: &Path, dir: &Path, create: bool) -> Result<Value> {
    let spec = std::str::from_utf8(EXTENSION)?;
    let mut roots = vec![];
    for name in ["physical", "switches", "price"] {
        let digest = sha256_hex(&fs::read(data.join(format!("{name}.out")))?);
        if !spec.contains(&digest) {
            return Err("compact input changed".into());
        }
        roots.push(digest);
    }
    let previous: Value = serde_json::from_slice(&fs::read(data.join("physical.out"))?)?;
    if create {
        fs::create_dir(dir)?;
    }
    let mut rows = vec![];
    for w in WIDTHS {
        for shape in SHAPES {
            let original = &previous["rows"]
                .as_array()
                .ok_or("missing baselines")?
                .iter()
                .find(|r| r["shape"] == shape && r["layout"] == "Log")
                .ok_or("missing Log")?["files"];
            let facts = compact::history(shape, w)?;
            let id = index::identity(&facts, shape, "Log", 4);
            let run = edge::temporal::seal(shape, "Log", &facts, &id)?;
            let feed = index::feed(&facts);
            let mut first = None;
            for codec in CODECS {
                let layout = codec.name();
                let location = dir.join(format!("{shape}-{layout}-{w}"));
                let table = compact::make(&facts, shape, codec, w)?;
                let anchor = compact::anchor(&table, &feed, run.root, id, codec, w);
                let (files, fence) = disk::store(&location, create, &table, &feed, &run, &anchor)?;
                if original["bodies"] != files["bodies"]
                    || ["feed.bin", "records.bin"]
                        .iter()
                        .any(|p| (files["manifest"][*p] == original["manifest"][*p]) != (w == 1))
                {
                    return Err("inconsistent log identity".into());
                }
                validate(&location, shape, codec, w, fence.anchor)?;
                let results = probes(&location, shape, codec, &facts, fence)?;
                if first.as_ref().is_some_and(|v| v != &results["answers"]) {
                    return Err("different compact answers".into());
                }
                first = Some(results["answers"].clone());
                rows.push(json!({"layout":layout,"shape":shape,"width":w,"files":files,"results":results,
                    "branch_bytes":codec.lookup(table.longest,w),"whole_bytes":table.sizes.iter().max()}));
            }
        }
    }
    if fs::read_dir(dir)?.count() != 48 {
        return Err("missing compact directory".into());
    }
    let report = json!({"schema":"qoredb-select/compact/v1","qualification_evidence":false,
        "plan_sha256":sha256_hex(PLAN),"extension_sha256":sha256_hex(EXTENSION),"inputs":roots,"rows":rows});
    if create {
        return Ok(report);
    }
    let raw = fs::read(data.join("compact.out"))?;
    if raw != format!("{report}\n").as_bytes() {
        return Err("incorrect compact receipt".into());
    }
    Ok(json!({"ok":true,"schema":"qoredb-select/compact-audit/v1","sha256":sha256_hex(&raw)}))
}
