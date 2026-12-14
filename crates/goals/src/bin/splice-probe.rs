//! Single resident CPU chronology and deterministic sealed-content checks.
#[path = "splice-probe/controls.rs"]
mod controls;
use qoredb_goals::{
    canonical::{digest_of, sha256_hex},
    ingress::body,
    splice::{
        self, Edit, Index, Seal,
        binding::{Grant, Header, Receipt, compare},
        plan::{self, Access, Price},
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{env, error::Error, fs, hint::black_box, io::Write, path::Path, time::Instant};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const SPEC: &[u8] = include_bytes!("../../../../docs/research/splice-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/splice-protocol.md");
const PAGES: [u32; 4] = [256, 1024, 4096, 16384];
const SHAPES: [&str; 5] = ["Dot", "Shift", "Scatter", "Block", "Fresh"];
const LIMIT: u64 = 13896;
const N: u32 = 100000;
const GENERATIONS: usize = 32;
const CASES: usize = PAGES.len() * SHAPES.len();

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Row {
    generation: usize,
    page: u32,
    shape: String,
    warmup: bool,
    build_ns: [u64; 3],
    sites_ns: [u64; 3],
    compare_ns: u64,
    elapsed_ns: u64,
    debit_ns: u64,
    roots: [String; 3],
    request: String,
    receipt: String,
    count: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Trial {
    schema: String,
    plan_sha256: String,
    protocol_sha256: String,
    qualification_evidence: bool,
    rows: Vec<Row>,
}

fn spec() -> Result<()> {
    let p: Value = serde_json::from_slice(SPEC)?;
    if sha256_hex(SPEC) != "745bcecb91e9f8fcfedc3dc4ca1eb4f75aced3fc3c71c70d492638a2a25af0b6"
        || p["pages"] != json!(PAGES)
        || p["shapes"] != json!(SHAPES)
        || p["limit_ns"] != LIMIT
        || p["bytes"] != N
        || p["generations"] != GENERATIONS
    {
        return Err("unexpected splice study".into());
    }
    Ok(())
}

fn price(page: u32, edits: &[Edit]) -> Result<Price> {
    Ok(plan::price(N, page, &splice::shapes(edits)?)?)
}

fn context(page: u32, generation: usize, base: Option<Seal>) -> Grant {
    let current = Header {
        tenant: 1,
        branch: 2,
        object: 31,
        actor: 3,
        policy: 9,
        generation: generation as u64 + 1,
        order: 2,
        retry: 70 + generation as u64,
        predecessor: base.map_or([0; 32], |s| s.hash),
    };
    Grant {
        current,
        page,
        base_bytes: N,
        base,
        access: if base.is_some() {
            Access::Pinned
        } else {
            Access::Missing
        },
    }
}

fn case(i: usize) -> (usize, u32, &'static str) {
    let generation = i / CASES;
    let n = (i + generation) % CASES;
    (
        generation,
        PAGES[n / SHAPES.len()],
        SHAPES[n % SHAPES.len()],
    )
}

fn model() -> Result<Value> {
    let mut rows = vec![];
    let base = body(1);
    for page in PAGES {
        let idx = Index::build(&base, page)?;
        for shape in SHAPES {
            let edits = splice::fixture(shape, 1)?;
            let price = price(page, &edits)?;
            let proof = idx.prove(&edits)?;
            let grant = context(page, 1, (shape != "Fresh").then(|| idx.seal()));
            let proposal = grant.propose(Some(&idx), grant.current, &edits)?;
            let (data, root) = splice::oracle::reference(&base, page, &edits)?;
            if root != proposal.root || price.output_bytes != N || data.len() != N as usize {
                return Err("reference disagrees with prepared root".into());
            }
            let bound = LIMIT.checked_sub(price.zero_ns);
            rows.push(
                json!({"page":page,"shape":shape,"price":price,"max_flight_ns":bound,
                "body_sha256":sha256_hex(&data),"proof_sha256":digest_of(&proof)?,
                "projection":proposal.root,"command_sha256":digest_of(&edits)?,
                "image_copy_floor_ns":N,"index_per_site":price.base_index_bytes,
                "all_sites_ns":3*price.site_ns}),
            );
        }
    }
    Ok(
        json!({"schema":"qoredb-splice/model/v1","qualification_evidence":false,
        "plan_sha256":sha256_hex(SPEC),"protocol_sha256":sha256_hex(PROTOCOL),
        "controls":controls::run()?,"rows":rows}),
    )
}

fn timed(i: usize) -> Result<Row> {
    let (generation, page, shape) = case(i);
    let mut indexes = Vec::with_capacity(3);
    let mut build_ns = [0; 3];
    if shape != "Fresh" {
        let raw = body(generation as u64);
        for stamp in &mut build_ns {
            let start = Instant::now();
            let idx = black_box(Index::build(black_box(&raw), page)?);
            *stamp = start.elapsed().as_nanos() as u64;
            indexes.push(idx);
        }
    }
    let grant = context(page, generation, indexes.first().map(Index::seal));
    let edits = splice::fixture(shape, generation as u64)?;
    let commands = [edits.clone(), edits.clone(), edits];
    let mut receipts = Vec::with_capacity(3);
    let mut sites_ns = [0; 3];
    for (j, stamp) in sites_ns.iter_mut().enumerate() {
        let start = Instant::now();
        let receipt = black_box(grant.propose(
            black_box(indexes.get(j)),
            black_box(grant.current),
            black_box(&commands[j]),
        )?);
        *stamp = start.elapsed().as_nanos() as u64;
        receipts.push(receipt);
    }
    let start = Instant::now();
    compare(black_box(&receipts[0]), black_box(&receipts[1..]))?;
    let compare_ns = start.elapsed().as_nanos() as u64;
    let elapsed_ns = *sites_ns.iter().max().unwrap() + compare_ns;
    let debit_ns = elapsed_ns + price(page, &commands[0])?.command_bytes + 160;
    Ok(Row {
        generation,
        page,
        shape: shape.into(),
        warmup: generation == 0,
        build_ns,
        sites_ns,
        compare_ns,
        elapsed_ns,
        debit_ns,
        roots: std::array::from_fn(|j| sha256_hex(&receipts[j].root.wire())),
        request: hex(&receipts[0].request),
        receipt: hex(&receipts[0].bound),
        count: receipts[0].root.count,
    })
}

fn hex(bytes: &[u8; 32]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for b in bytes {
        write!(out, "{b:02x}").unwrap();
    }
    out
}

fn verify_one(i: usize, r: &Row) -> Result<String> {
    let (g, p, shape) = case(i);
    if (r.generation, r.page, r.shape.as_str(), r.warmup) != (g, p, shape, g == 0) {
        return Err("sequence or warmup changed".into());
    }
    if r.sites_ns.iter().any(|&n| n == 0 || n > 10_000_000_000)
        || r.build_ns
            .iter()
            .any(|&n| (n == 0) != (shape == "Fresh") || n > 10_000_000_000)
        || r.compare_ns > 10_000_000_000
        || r.elapsed_ns != r.sites_ns.iter().max().unwrap() + r.compare_ns
    {
        return Err("invalid site chronology".into());
    }
    let edits = splice::fixture(shape, g as u64)?;
    if r.debit_ns != r.elapsed_ns + price(p, &edits)?.command_bytes + 160 {
        return Err("invalid service debit".into());
    }
    let base = body(g as u64);
    let index = if shape != "Fresh" {
        Some(Index::build(&base, p)?)
    } else {
        None
    };
    let grant = context(p, g, index.as_ref().map(Index::seal));
    let Receipt {
        request,
        root,
        bound,
    } = grant.propose(index.as_ref(), grant.current, &edits)?;
    let (data, expected) = splice::oracle::reference(&base, p, &edits)?;
    let digest = sha256_hex(&expected.wire());
    if root != expected
        || r.count != expected.count
        || r.roots.iter().any(|v| *v != digest)
        || r.request != hex(&request)
        || r.receipt != hex(&bound)
    {
        return Err("request or projection differs from full scan".into());
    }
    Ok(sha256_hex(&data))
}

fn audit(bytes: &[u8]) -> Result<Value> {
    let t: Trial = serde_json::from_slice(bytes)?;
    if t.schema != "qoredb-splice/probe/v1"
        || t.plan_sha256 != sha256_hex(SPEC)
        || t.protocol_sha256 != sha256_hex(PROTOCOL)
        || t.qualification_evidence
        || t.rows.len() != GENERATIONS * CASES
    {
        return Err("wrong trial header or size".into());
    }
    let mut full = std::collections::BTreeMap::new();
    for (i, r) in t.rows.iter().enumerate() {
        let digest = verify_one(i, r).map_err(|e| format!("row {i}: {e}"))?;
        if full
            .insert((r.generation, &r.shape), digest.clone())
            .is_some_and(|x| x != digest)
        {
            return Err("same edit different bytes across page sizes".into());
        }
    }
    Ok(
        json!({"schema":"qoredb-splice/verify/v1","ok":true,"qualification_evidence":false,
        "probe_sha256":sha256_hex(bytes),"rows":t.rows.len(),"timed":t.rows.len()-CASES,
        "unique_cases":full.len(),"site_roots":3*t.rows.len(),"controls":controls::run()?}),
    )
}

fn measure(path: &Path) -> Result<Value> {
    let mut file = fs::File::create_new(path)?;
    let trial = Trial {
        schema: "qoredb-splice/probe/v1".into(),
        plan_sha256: sha256_hex(SPEC),
        protocol_sha256: sha256_hex(PROTOCOL),
        qualification_evidence: false,
        rows: (0..GENERATIONS * CASES).map(timed).collect::<Result<_>>()?,
    };
    let bytes = serde_json::to_vec(&trial)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(json!({"rows":trial.rows.len(),"sha256":sha256_hex(&bytes)}))
}

fn main() -> Result<()> {
    spec()?;
    let args: Vec<_> = env::args().skip(1).collect();
    let result = match args.as_slice() {
        [cmd] if cmd == "model" => model()?,
        [cmd, file] if cmd == "measure" => measure(Path::new(file))?,
        [cmd, file] if cmd == "verify" => audit(&fs::read(file)?)?,
        _ => return Err("usage: splice-probe model | measure FRESH_FILE | verify FILE".into()),
    };
    println!("{}", serde_json::to_string(&result)?);
    Ok(())
}
