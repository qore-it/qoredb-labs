//! Summarize verified deployment screens without borrowing a cheaper layout mid-history.
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env,
    error::Error,
    fs,
    io::{BufRead, BufReader},
};

const SPEC: &[u8] = include_bytes!("../../../../docs/research/topology-plan.json");
type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
struct Bill {
    body: u64,
    stored: u64,
    read: u64,
    write: u64,
    query: u64,
    ingress: u64,
    restore: u64,
    source: [u64; 2],
    link: [u64; 2],
    blockers: u8,
    directional: bool,
    overlap: bool,
    uncached: bool,
    worst: bool,
    all_local: bool,
}

#[derive(Deserialize)]
struct Row {
    id: usize,
    pb: u64,
    layout: String,
    demand: String,
    slow: u64,
    timing: bool,
    limit: Option<u64>,
    at: Option<Bill>,
    next: Option<Bill>,
    samples: [Bill; 5],
}

#[derive(Default, Serialize)]
struct Totals {
    pb: u64,
    layout: String,
    demand: String,
    slow: u64,
    shape: String,
    ppm: u64,
    n: usize,
    timed: usize,
    shared: usize,
    links: usize,
    fit: usize,
    joint: usize,
    directional: usize,
    overlap: usize,
    uncached: usize,
    worst: usize,
    ideal: usize,
    impossible: usize,
    tightest: Option<u64>,
    largest: Option<u64>,
    storage: u64,
    query: u64,
    read: u64,
    write: u64,
    ingress: u64,
    source: u64,
    link: u64,
    peak: u64,
    min_restore: u64,
    worst_id: usize,
}

impl Totals {
    fn add(&mut self, r: &Row, b: &Bill, label: &str) -> Result<()> {
        if self.n == 0 {
            self.layout = r.layout.clone();
            self.demand = r.demand.clone();
            self.pb = r.pb;
            self.slow = r.slow;
            self.shape = label.to_owned();
            self.ppm = b.body;
            self.query = b.query;
            self.min_restore = b.restore;
        }
        if self.n != r.id
            || b.body != self.ppm
            || b.query != self.query
            || (b.blockers == 0) != r.limit.is_some_and(|v| b.body <= v)
        {
            return Err("inconsistent sample, calendar or boundary".into());
        }
        self.n += 1;
        self.timed += usize::from(r.timing);
        self.shared += usize::from(b.blockers & 64 == 0);
        self.links += usize::from(b.blockers & 3 == 0);
        self.fit += usize::from(b.blockers == 0);
        self.joint += usize::from(r.timing && b.blockers == 0);
        self.directional += usize::from(r.timing && b.directional);
        self.overlap += usize::from(r.timing && b.overlap);
        self.uncached += usize::from(r.timing && b.uncached);
        self.worst += usize::from(r.timing && b.worst);
        self.ideal += usize::from(r.timing && b.all_local);
        if let Some(x) = r.limit {
            self.tightest = Some(self.tightest.map_or(x, |v| v.min(x)));
            self.largest = self.largest.max(Some(x));
        } else {
            self.impossible += 1;
        }
        self.storage = self.storage.max(b.stored);
        self.read = self.read.max(b.read);
        self.write = self.write.max(b.write);
        self.ingress = self.ingress.max(b.ingress);
        self.min_restore = self.min_restore.min(b.restore);
        self.source = self.source.max(b.source[0].max(b.source[1]));
        self.link = self.link.max(b.link[0].max(b.link[1]));
        if b.read + b.write > self.peak {
            self.peak = b.read + b.write;
            self.worst_id = r.id;
        }
        Ok(())
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [ledger, cost] = args.as_slice() else {
        return Err("usage: topology-table LEDGER COST".into());
    };
    let c: Value = serde_json::from_slice(&fs::read(cost)?)?;
    let spec: Value = serde_json::from_slice(SPEC)?;
    if c["ledger_sha256"] != sha256_hex(&fs::read(ledger)?)
        || c["qualification_evidence"] != false
        || c["plan_sha256"] != sha256_hex(SPEC)
    {
        return Err("changed ledger".into());
    }
    let mut sums = BTreeMap::new();
    for line in BufReader::new(fs::File::open(ledger)?).lines() {
        let r: Row = serde_json::from_str(&line?)?;
        if r.at.as_ref().map(|a| a.body) != r.limit
            || r.at.as_ref().is_some_and(|a| a.blockers != 0)
            || r.next.as_ref().map(|b| b.body)
                != match r.limit {
                    Some(1_000_000) => None,
                    None => Some(0),
                    Some(n) => Some(n + 1),
                }
            || r.next.as_ref().is_some_and(|b| b.blockers == 0)
        {
            return Err("missing boundary witness".into());
        }
        for (i, b) in r.samples.iter().enumerate() {
            let label = if i == 0 {
                "Raw"
            } else {
                spec["shapes"][i - 1].as_str().ok_or("shape")?
            };
            let key = (r.pb, r.layout.clone(), r.demand.clone(), r.slow, i);
            sums.entry(key)
                .or_insert_with(Totals::default)
                .add(&r, b, label)?;
        }
    }
    if sums.len() != 480 || sums.values().any(|s| s.n != 192 || s.timed != 87) {
        return Err("incomplete summary".into());
    }
    let rows: Vec<_> = sums.values().collect();
    println!(
        "{}",
        json!({"rows":rows,"ledger_sha256":c["ledger_sha256"],"qualification_evidence":false,
        "schema":"qoredb-topology/table/v1"})
    );
    Ok(())
}
