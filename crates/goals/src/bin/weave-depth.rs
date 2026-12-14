//! Cross-run directory geometry, cold paths and minimum projection certificates.
#[path = "weave-depth/check.rs"]
mod check;
use qoredb_goals::{
    canonical::sha256_hex,
    weave::{self, BAND, DEPTHS, LAYOUTS, PAGE, PATHS, SHAPES},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    error::Error,
    fs,
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const PLAN: &[u8] = include_bytes!("../../../../docs/research/weave-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/weave-protocol.md");
const COST: &[u8] = include_bytes!("../../../../docs/research/weave-cost.md");

fn binding(dir: &Path) -> Result<()> {
    let spec: Value = serde_json::from_slice(PLAN)?;
    if spec["runs"] != json!(DEPTHS)
        || spec["shapes"] != json!(SHAPES)
        || spec["layouts"] != json!(LAYOUTS)
        || spec["select_sha256"] != sha256_hex(&fs::read(dir.join("select.json"))?)
        || spec["price_sha256"] != sha256_hex(&fs::read(dir.join("compact-price.out"))?)
        || sha256_hex(PLAN) != "3fe88efc3f2771ba35829487c9c498a5155acd43f63c54c16e93f84b32935904"
        || sha256_hex(PROTOCOL)
            != "6005e5f0fa5532c988737c9983fe11ae78aa90df4d62790a5cf548381d88eec1"
        || sha256_hex(COST) != "4deee9967ccf9e77aed262272132844a9611ffb92b177d08e25e528d4ae63f94"
    {
        return Err("changed cross-run study".into());
    }
    Ok(())
}

fn len(path: usize, runs: usize) -> usize {
    BAND * (runs + usize::from(!path.is_multiple_of(4)))
}
fn paths(shape: &str, runs: usize) -> Vec<Vec<u32>> {
    (0..PATHS)
        .map(|p| weave::clocks(shape, p / 4, p % 4, runs))
        .collect()
}

fn prefixes(shape: &str) -> Result<Vec<[[usize; 2]; 4]>> {
    let hist = paths(shape, 128);
    let mut introduced = vec![vec![0; 129]; PATHS];
    for (p, times) in hist.iter().enumerate() {
        for m in weave::marks(times)? {
            let (run, _, _) = weave::location(p % 4, m.introduced_at);
            introduced[p][run + 1] += 1;
        }
    }
    let mut sizes = vec![[[0; 2]; 4]];
    for r in 1..=128 {
        let mut totals = [[0usize; 2]; 4];
        for (p, counts) in introduced.iter_mut().enumerate() {
            counts[r] += counts[r - 1];
            let n = len(p, r);
            let k = counts[r];
            for (cell, s) in totals
                .iter_mut()
                .zip([4 * n, 2 * (n / BAND) + 4 * k, 8 * n, 8 * k])
            {
                cell[0] = weave::offset(cell[0], s) + s;
                cell[1] += s;
            }
        }
        for t in &mut totals {
            t[0] = t[0].div_ceil(PAGE);
        }
        sizes.push(totals);
    }
    Ok(sizes)
}

fn tree_peak(measures: &[&check::Trial], index: usize) -> Result<(usize, usize, Value)> {
    let (key, m) = measures
        .iter()
        .enumerate()
        .max_by_key(|(_, m)| m.peaks[index].work)
        .ok_or("no work")?;
    let (page, p) = measures
        .iter()
        .enumerate()
        .max_by_key(|(_, m)| m.peaks[index].cold)
        .ok_or("no pages")?;
    let a = &m.peaks[index];
    let b = &p.peaks[index];
    Ok((
        a.work,
        b.cold,
        json!({"bytes":[key,a.cut,a.time],"pages":[page,b.page_cut,b.page_time]}),
    ))
}

fn one(
    shape: &str,
    runs: usize,
    charges: &[[[usize; 2]; 4]],
    rows: &mut Vec<Value>,
    proofs: &mut Vec<Value>,
) -> Result<()> {
    let vectors = paths(shape, runs);
    let trials = check::measure(&vectors)?;
    let measures: Vec<_> = vectors.iter().map(|v| &trials[v]).collect();
    let points = measures.iter().map(|m| m.points).sum::<usize>();
    let marks = measures.iter().map(|m| m.events.len()).sum::<usize>();
    let positions = vectors.iter().map(Vec::len).sum::<usize>();
    let restored = measures.iter().map(|m| m.restored).sum::<usize>();
    let backfill = measures
        .iter()
        .enumerate()
        .map(|(p, m)| {
            m.events
                .iter()
                .filter(|e| {
                    weave::location(p % 4, e.position).0
                        != weave::location(p % 4, e.introduced_at).0
                })
                .count()
        })
        .sum::<usize>();
    let stale = measures.iter().map(|m| m.wrong).sum::<usize>();
    let peak = measures.iter().map(|m| m.peak).max();
    let map: Vec<_> = measures.iter().map(|m| m.events.len()).collect();
    let restored_keys: Vec<_> = measures.iter().map(|m| m.restored).collect();
    let details: Vec<_> = measures
        .iter()
        .enumerate()
        .filter(|_| runs == 2)
        .map(|(p, m)| json!({"path":p,"marks":m.events,"lost":m.witness}))
        .collect();
    proofs.push(
        json!({"shape":shape,"runs":runs,"positions":positions,"points":points,"marks":marks,
        "restored":restored,"earlier_run":backfill,"without_restoration_wrong":stale,
        "max_added":peak,"path_counts":map,"path_restored":restored_keys,"details":details}),
    );
    for (j, layout) in LAYOUTS.iter().enumerate() {
        let encoded = weave::directory(&vectors, layout)?;
        let [pages, key_bytes] = charges[runs][j];
        let [old_pages, old_bytes] = charges[runs - 1][j];
        let prefix_pages = charges[1..=runs].iter().map(|x| x[j][0]).sum::<usize>();
        if pages * PAGE != encoded.bytes.len() || key_bytes != encoded.sizes.iter().sum::<usize>() {
            return Err("prefix geometry does not reproduce sealed map".into());
        }
        let (work, cold, witness) = if j < 2 {
            let (p, &n) = encoded
                .sizes
                .iter()
                .enumerate()
                .max_by_key(|(_, n)| *n)
                .ok_or("missing path")?;
            (n, n.div_ceil(PAGE), json!({"path":p}))
        } else {
            tree_peak(&measures, j - 2)?
        };
        let max_path = vectors.iter().map(Vec::len).max().unwrap();
        let sort_bytes = if j < 2 {
            0
        } else {
            encoded.sizes.iter().max().copied().unwrap()
        };
        rows.push(json!({"shape":shape,"layout":layout,"runs":runs,"pages":pages,"key_bytes":key_bytes,
            "old_pages":old_pages,"old_bytes":old_bytes,"prefix_pages":prefix_pages,
            "work":work,"cold":cold,"witness":witness,"sizes":encoded.sizes,"positions":positions,
            "builder":{"clock_bytes":positions*4,"largest_sort":sort_bytes,"max_path":max_path,
                "output":encoded.bytes.len()+encoded.pointers.len()},
            "index_sha256":sha256_hex(&encoded.bytes),"pointers_sha256":sha256_hex(&encoded.pointers)}));
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [data] = args.as_slice() else {
        return Err("usage: weave-depth DATA".into());
    };
    binding(Path::new(data))?;
    let mut rows = vec![];
    let mut proofs = vec![];
    for shape in SHAPES {
        let cost = prefixes(shape)?;
        for r in DEPTHS {
            one(shape, r, &cost, &mut rows, &mut proofs)?;
        }
    }
    println!(
        "{}",
        json!({"schema":"qoredb-weave/depth/v1","plan_sha256":sha256_hex(PLAN),
        "protocol_sha256":sha256_hex(PROTOCOL),"cost_sha256":sha256_hex(COST),
        "qualification_evidence":false,"rows":rows,"proofs":proofs})
    );
    Ok(())
}
