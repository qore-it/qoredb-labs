use super::*;
use qoredb_goals::temporal::compact::{self, CODECS, WIDTHS};

const EXTENSION: &[u8] = include_bytes!("../../../../../docs/research/select-compact.md");

pub(super) fn miss(sizes: &[usize], runs: u128, mut remaining: u128) -> u128 {
    let mut order = sizes.to_vec();
    order.sort_unstable();
    let mut absent = 0;
    for size in order {
        let n = size as u128;
        let used = runs.min(remaining / n);
        remaining -= used * n;
        absent += runs - used;
    }
    (absent * ONE).div_ceil(sizes.len() as u128 * runs)
}

pub(crate) fn run(dir: &Path) -> Result<Value> {
    let (edge, grid) = inputs(dir)?;
    let raw = fs::read(dir.join("compact.out"))?;
    let physical: Value = serde_json::from_slice(&raw)?;
    let audit: Value = serde_json::from_slice(&fs::read(dir.join("audit-compact.out"))?)?;
    if audit["ok"] != true
        || audit["sha256"] != sha256_hex(&raw)
        || physical["extension_sha256"] != sha256_hex(EXTENSION)
        || physical["plan_sha256"] != sha256_hex(PROFILE)
        || physical["qualification_evidence"] != false
    {
        return Err("unverified compact inputs".into());
    }
    let mut observations = physical["rows"]
        .as_array()
        .ok_or("no compact study")?
        .iter();
    let mut samples = vec![];
    for width in WIDTHS {
        for shape in SHAPES {
            let facts = compact::history(shape, width)?;
            for codec in CODECS {
                let r = observations.next().ok_or("missing compact trial")?;
                let mut files: Files = serde_json::from_value(r["files"].clone())?;
                let table = compact::make(&facts, shape, codec, width)?;
                let lookup = codec.lookup(table.longest, width);
                if r["shape"] != shape
                    || r["layout"] != codec.name()
                    || r["width"] != width
                    || r["branch_bytes"] != lookup
                    || r["whole_bytes"] != *table.sizes.iter().max().ok_or("empty compact map")?
                    || files.sizes != table.sizes
                    || files.longest != table.longest
                    || files.occupancy != table.occupancy
                    || files.index != table.bytes.len()
                    || files.replay != 20480
                    || files.auxiliary_pages * 4096 != files.index + files.replay
                    || files.anchor != 384 + files.auxiliary_pages * 32
                    || r["files"]["manifest"]["index.bin"] != sha256_hex(&table.bytes)
                {
                    return Err("incorrect compact input price".into());
                }
                files.compact_lookup = Some(lookup);
                samples.push((width, shape, codec.name(), files));
            }
        }
    }
    if observations.next().is_some() {
        return Err("unexpected compact data".into());
    }
    let mut rows = vec![];
    for previous in edge["rows"]
        .as_array()
        .ok_or("missing prior")?
        .iter()
        .filter(|r| r["canopy"]["depth"] == 6)
    {
        let old: Previous = serde_json::from_value(previous.clone())?;
        old.check(previous, &grid)?;
        for &(w, shape, layout, ref files) in &samples {
            for entire in [false, true] {
                let mut row = group(&grid, &old, shape, layout, files, entire)?;
                row["width"] = json!(w);
                rows.push(row);
            }
        }
    }
    if rows.len() != 3072 {
        return Err("missing compact prices".into());
    }
    Ok(
        json!({"schema":"qoredb-select/compact-price/v1","plan_sha256":sha256_hex(PROFILE),
        "extension_sha256":sha256_hex(EXTENSION),"compact_sha256":sha256_hex(&raw),
        "qualification_evidence":false,"miss_ppm":POINTS,"gb":MEMORY,"rows":rows}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_matches_every_subset() {
        let lengths = [5, 7, 3, 2];
        for budget in 0..=34 {
            let best = (0..256u32)
                .filter(|mask| {
                    let bytes: usize = (0..8)
                        .filter(|i| mask >> i & 1 != 0)
                        .map(|i| lengths[i % 4])
                        .sum();
                    bytes <= budget
                })
                .map(u32::count_ones)
                .max()
                .unwrap();
            assert_eq!(
                miss(&lengths, 2, budget as u128),
                u128::from(8 - best) * 125000
            );
        }
    }
}
