//! Check release proofs and intersect preparation, deadlines and storage by case.
#[path = "ingress-ledger/paths.rs"]
mod paths;
#[path = "ingress-ledger/prices.rs"]
mod prices;

use qoredb_goals::canonical::sha256_hex;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{env, error::Error, fs, path::Path};

const SPEC: &[u8] = include_bytes!("../../../../docs/research/ingress-plan.json");
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const ARMS: [&str; 6] = ["Serial", "Joined", "Log", "Local", "Known", "Resident"];
const SIZES: [usize; 4] = [4, 8, 16, 32];
const FLIGHTS: [u64; 4] = [0, 250, 1000, 5000];

#[derive(Deserialize)]
struct Graph {
    id: usize,
    arm: String,
    k: usize,
    pieces: u64,
    skew: u64,
    times: [u64; 4],
    active_ns: [u64; 3],
    limit: Option<u64>,
    nodes: usize,
    facts: usize,
    omitted: usize,
    plan_sha256: String,
    proof_sha256: String,
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [folder, graphs, certs] = args.as_slice() else {
        return Err("usage: ingress-ledger DATA GRAPH PATHS".into());
    };
    let data = Path::new(folder);
    let spec: Value = serde_json::from_slice(SPEC)?;
    let raw = fs::read(graphs)?;
    let mut manifest: Value = serde_json::from_slice(&raw)?;
    let graph_sha = sha256_hex(&raw);
    let inputs = fs::read(data.join("boundaries.out"))?;
    let mut totals: Value = serde_json::from_slice(&inputs)?;
    if manifest["plan_sha256"] != sha256_hex(SPEC)
        || manifest["schema"] != "qoredb-ingress/paths/v1"
        || manifest["qualification_evidence"] != false
        || totals["plan_sha256"] != sha256_hex(SPEC)
        || totals["graph_sha256"] != graph_sha
        || totals["modes"] != json!(["Pipeline", "Mixed", "Turn"])
        || totals["qualification_evidence"] != false
        || totals["schema"] != "qoredb-ingress/boundary/v1"
    {
        return Err("wrong plan or boundary binding".into());
    }
    let prefix = fs::read(data.join("prefix.json"))?;
    let topology = fs::read(data.join("topology.json"))?;
    let ledger = fs::read(data.join("ledger.ndjson"))?;
    let mix = fs::read(data.join("mix.json"))?;
    if sha256_hex(&prefix) != spec["prefix_sha256"]
        || sha256_hex(&topology) != spec["topology_sha256"]
        || sha256_hex(&ledger) != spec["ledger_sha256"]
        || sha256_hex(&mix) != spec["mix_sha256"]
    {
        return Err("changed historical observation".into());
    }
    let previous: Value = serde_json::from_slice(&prefix)?;
    let cold: Value = serde_json::from_slice(&topology)?;
    if previous["critical"]["bulk_limit_ns"] != 13896
        || previous["profile"]["topology_sha256"] != spec["topology_sha256"]
        || cold["audit"]["ledger_sha256"] != spec["ledger_sha256"]
    {
        return Err("unmatched predecessor".into());
    }
    let rows: Vec<Graph> = serde_json::from_value(manifest["rows"].take())?;
    if rows.len() != 144 || fs::read_dir(certs)?.count() != 144 {
        return Err("incomplete graphs".into());
    }
    let mut count = 0;
    for (index, g) in rows.iter().enumerate() {
        count += paths::check(Path::new(certs), index, g)?;
    }
    let budgets = prices::budgets(
        &ledger,
        &serde_json::from_slice(&mix)?,
        totals["rows"].take(),
    )?;
    let scored = prices::score(&rows, &budgets)?;
    println!(
        "{}",
        json!({"schema":"qoredb-ingress/prices/v1","qualification_evidence":false,
        "plan_sha256":sha256_hex(SPEC),"graph_sha256":graph_sha,"boundary_sha256":sha256_hex(&inputs),
        "actions":count,"graphs":rows.len(),"critical_ns":13896,"order":["Pipeline","Mixed","Turn","Fill"],
        "storage":budgets,"rows":scored})
    );
    Ok(())
}
