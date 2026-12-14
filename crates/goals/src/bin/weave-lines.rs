//! A common-placement lower bound from two exact read traces.
use qoredb_goals::{
    canonical::sha256_hex,
    weave::{self, Probe},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    error::Error,
    fs,
    path::Path,
};

const NOTE: &[u8] = include_bytes!("../../../../docs/research/weave-lines.md");
const LIMIT: usize = 2048;
const RATE: u64 = 200_000_000;
type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Traces = BTreeMap<Vec<usize>, (usize, i64)>;

struct Tree {
    rows: Vec<(i64, usize, usize)>,
    depth: Vec<usize>,
}

impl Tree {
    fn new(data: &[u8]) -> Self {
        let rows: Vec<_> = data
            .as_chunks::<8>()
            .0
            .iter()
            .map(|r| {
                (
                    i64::from(u32::from_le_bytes(r[..4].try_into().unwrap())),
                    u16::from_le_bytes([r[4], r[5]]) as usize,
                    u16::from_le_bytes([r[6], r[7]]) as usize,
                )
            })
            .collect();
        let mut tree = Tree {
            depth: vec![0; rows.len()],
            rows,
        };
        tree.level(0, tree.rows.len(), 0);
        tree
    }
    fn level(&mut self, l: usize, r: usize, h: usize) {
        if l >= r {
            return;
        }
        let k = (l + r) / 2;
        self.depth[k] = h;
        self.level(l, k, h + 1);
        self.level(k + 1, r, h + 1);
    }
    fn visit(&self, l: usize, r: usize, c: usize, t: i64, trace: &mut Vec<usize>) -> Option<usize> {
        if l >= r {
            return None;
        }
        let k = (l + r) / 2;
        trace.push(k);
        let (time, pos, minimum) = self.rows[k];
        if minimum > c {
            return None;
        }
        if time <= t {
            if let Some(p) = self.visit(k + 1, r, c, t, trace) {
                return Some(p);
            }
            if pos <= c {
                return Some(pos);
            }
        }
        self.visit(l, k, c, t, trace)
    }
    fn collect(&self, times: &[u32], data: &[u8]) -> Result<(Traces, usize)> {
        let cells: BTreeSet<_> = times.iter().copied().map(i64::from).chain([-1]).collect();
        let mut traces = Traces::new();
        let mut v = vec![];
        for c in 0..=times.len() {
            for &t in &cells {
                v.clear();
                let result = self.visit(0, self.rows.len(), c, t, &mut v);
                let mut q = Probe::default();
                if q.seek(data, c, t) != result || q.nodes != v.len() {
                    return Err("distinct search algorithm".into());
                }
                v.sort_unstable();
                if !traces.contains_key(&v) {
                    traces.insert(v.clone(), (c, t));
                }
            }
        }
        Ok((traces, (times.len() + 1) * cells.len()))
    }
}

fn pair(a: usize, b: usize, common: usize) -> usize {
    ((a + b - common).div_ceil(8) + common.div_ceil(8)).div_ceil(2)
}

fn best(keys: &[&Vec<usize>]) -> (usize, usize, usize, usize) {
    let first = keys[0].len();
    let single = first.div_ceil(8);
    for (i, a) in keys.iter().enumerate() {
        if 2 * a.len() + 7 <= 16 * single {
            break;
        }
        for (j, b) in keys.iter().enumerate().skip(i + 1) {
            if a.len() + b.len() + 7 <= 16 * single {
                break;
            }
            let mut other = b.iter().peekable();
            let mut common = 0;
            for item in *a {
                while other.peek().is_some_and(|&&u| u < *item) {
                    other.next();
                }
                common += usize::from(other.peek() == Some(&item));
            }
            let bound = pair(a.len(), b.len(), common);
            if bound > single {
                return (bound, i, j, common);
            }
        }
    }
    (single, 0, 0, first)
}

fn screen(traces: &Traces, levels: &[usize], free: usize, offset: usize, cap: usize) -> Value {
    let mut filtered = Traces::new();
    for (indices, &query) in traces {
        let key = indices
            .iter()
            .copied()
            .filter(|&i| levels[i] >= free)
            .collect();
        filtered.entry(key).or_insert(query);
    }
    let contiguous = |key: &&Vec<usize>| {
        let mut prev = None;
        let mut count = 0;
        for &i in *key {
            let line = (offset + i * 8) / 64;
            if prev != Some(line) {
                prev = Some(line);
                count += 1;
            }
        }
        count
    };
    let actual = filtered.keys().max_by_key(contiguous).unwrap();
    let mut keys: Vec<_> = filtered.keys().collect();
    keys.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
    keys.truncate(LIMIT);
    let (floor, i, j, shared) = best(&keys);
    let point = |key: &Vec<usize>| json!({"request":filtered[key],"nodes":key});
    json!({"free":free,"distinct":filtered.len(),"sample":keys.len(),
        "single":keys[0].len().div_ceil(8),"floor":floor,"shared":shared,
        "pair":[point(keys[i]),point(keys[j])],"refuted":floor>cap,"actual":contiguous(&actual),
        "contiguous":point(actual)})
}

fn number(v: &Value) -> Result<u64> {
    v.as_u64().ok_or("missing integer".into())
}
fn evaluate(row: &Value, prices: &[Value]) -> Result<Value> {
    let shape = row["shape"].as_str().ok_or("missing shape")?;
    let layout = row["layout"].as_str().ok_or("missing layout")?;
    let runs = number(&row["runs"])? as usize;
    let path = number(&row["witness"]["bytes"][0])? as usize;
    let sizes: Vec<usize> = serde_json::from_value(row["sizes"].clone())?;
    let offset = sizes[..path].iter().sum();
    let times = weave::clocks(shape, path / 4, path % 4, runs);
    let data = weave::encode(layout, &times)?;
    let tree = Tree::new(&data);
    let (traces, points) = tree.collect(&times, &data)?;
    let work = number(&row["work"])?;
    if data.len() != sizes[path] || traces.keys().map(Vec::len).max().unwrap() as u64 * 8 != work {
        return Err("witness does not reproduce logical charge".into());
    }
    let candidates: Vec<_> = prices
        .iter()
        .filter(|r| {
            r["shape"] == shape
                && r["layout"] == layout
                && r["runs"] == runs
                && r["pb"] == 2
                && r["slow"] == 25
                && r["allocation"] == 512
                && r["replace"] == true
                && r["churn"] == false
                && r["online"] == true
        })
        .collect();
    let [bill] = candidates.as_slice() else {
        return Err("wrong line price".into());
    };
    let base = &bill["case190"];
    if base["fits"] != true {
        return Err("no hit headroom".into());
    }
    let shared = 8_000_000_000 - number(&base["read"])? - number(&base["write"])?;
    let source = 2_560_000_000 - number(&base["source"])?;
    let fixed = number(&bill["directory"]["lookup"])? - work;
    let cost = number(&bill["directory"]["query_memory"])?;
    let room = cost + shared.min(source);
    let max_bytes = (room * 4096 / RATE) - fixed;
    let allowed = max_bytes / 64;
    if ((fixed + allowed * 64) * RATE).div_ceil(4096) > room
        || ((fixed + allowed * 64 + 64) * RATE).div_ceil(4096) <= room
    {
        return Err("bad line inversion".into());
    }
    let tests: Vec<_> = (0..4)
        .map(|free| screen(&traces, &tree.depth, free, offset, allowed as usize))
        .collect();
    Ok(
        json!({"shape":shape,"layout":layout,"runs":runs,"path":path,"probes":points,"offset":offset,
        "allowed":allowed,"query_bytes":max_bytes,"shared":shared,"source":source,"tests":tests}),
    )
}

fn read(path: &Path, name: &str) -> Result<(Value, String)> {
    let bytes = fs::read(path.join(format!("{name}.out")))?;
    let hash = sha256_hex(&bytes);
    if !std::str::from_utf8(NOTE)?.contains(&hash) {
        return Err("unbound price or policy input".into());
    }
    Ok((serde_json::from_slice(&bytes)?, hash))
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [dir] = args.as_slice() else {
        return Err("usage: weave-lines DATA".into());
    };
    let path = Path::new(dir);
    let (price, hash) = read(path, "price")?;
    let (joint, matched) = read(path, "joint")?;
    let depth = fs::read(path.join("depth.out"))?;
    if joint["price_sha256"] != hash || price["depth_sha256"] != sha256_hex(&depth) {
        return Err("line depth mismatch".into());
    }
    let study: Value = serde_json::from_slice(&depth)?;
    let prices = price["rows"].as_array().ok_or("missing prices")?;
    let mut rows = vec![];
    for row in study["rows"].as_array().ok_or("missing depths")? {
        if matches!(row["layout"].as_str(), Some("Order" | "Pruned"))
            && matches!(number(&row["runs"])?, 2 | 8 | 32 | 64 | 128)
        {
            rows.push(evaluate(row, prices)?);
        }
    }
    if rows.len() != 40 {
        return Err("missing line trials".into());
    }
    println!(
        "{}",
        json!({"schema":"qoredb-weave/lines/v1","qualification_evidence":false,
        "diagnostic_sha256":sha256_hex(NOTE),"price_sha256":hash,"joint_sha256":matched,"rows":rows})
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_full_sets_cannot_share_only_a_root() {
        let a: Vec<_> = (0..16).collect();
        let b: Vec<_> = (15..31).collect();
        assert_eq!(best(&[&a, &b]), (3, 0, 1, 1));
        assert_eq!(pair(16, 16, 8), 2);
        assert_eq!(pair(0, 0, 0), 0);
    }
    #[test]
    fn pruning_matches_all_pairs() {
        for m in 1..33 {
            let mut rows: Vec<Vec<_>> = (0..34)
                .map(|i| (0..m + i % 5).map(|n| (n + i * 3) % 63).collect())
                .collect();
            for v in &mut rows {
                v.sort_unstable();
            }
            rows.sort_by_key(|v| std::cmp::Reverse(v.len()));
            let mut full = 0;
            for a in &rows {
                for b in &rows {
                    let common = a.iter().filter(|x| b.contains(x)).count();
                    full = full.max(pair(a.len(), b.len(), common));
                }
            }
            assert_eq!(best(&rows.iter().collect::<Vec<_>>()).0, full);
        }
    }
}
