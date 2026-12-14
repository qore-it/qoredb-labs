use qoredb_goals::{
    TaskKey,
    canonical::sha256_hex,
    ingress::body,
    splice::{
        fields::{self, Band, Plan},
        fixture,
        plan::price,
        shapes,
    },
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, env, error::Error, fs, path::Path};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const NOTE: &[u8] = include_bytes!("../../../../docs/research/splice-fields.md");
const SPEC: &[u8] = include_bytes!("../../../../docs/research/splice-plan.json");

fn uniform() -> Result<Value> {
    let edits = shapes(&fixture("Scatter", 1)?)?;
    let mut best = [(u64::MAX, 0); 2];
    let mut fits = [0; 2];
    let mut tab = Vec::new();
    for page in 2..=100000 {
        let p = price(100000, page, &edits)?;
        let mut paths = BTreeSet::new();
        let mut cuts = BTreeSet::new();
        let mut bytes = 0u64;
        let mut work = 0u64;
        for e in &edits {
            let i = e.at / page;
            if !cuts.insert(i) {
                continue;
            }
            let n = u64::from(page.min(100000 - i * page));
            bytes += n;
            work += 2 * (160 + n.div_ceil(2));
            let (mut l, mut h) = (0, 100000u32.div_ceil(page));
            while h - l > 1 {
                paths.insert((l, h));
                let m = (l + h) / 2;
                if i < m {
                    h = m;
                } else {
                    l = m;
                }
            }
        }
        let branches = paths.len() as u64;
        let opaque = branches + 1 - cuts.len() as u64;
        let proof = bytes + 4 * cuts.len() as u64 + 48 * opaque;
        if p.command_bytes != 200
            || p.old_merges != branches
            || p.opened_bytes != bytes
            || p.proof_bytes != proof
        {
            return Err(format!("uniform price mismatch at {page}").into());
        }
        let reseal = proof.max(200) + 420 + work + 256 * branches;
        for (i, ns) in [p.zero_ns, reseal].into_iter().enumerate() {
            best[i] = best[i].min((ns, page));
            fits[i] += u32::from(ns <= 13896);
            tab.extend(ns.to_le_bytes());
        }
    }
    Ok(
        json!({"widths":99999,"arms":["Fragments","Reseal"],"minimum_ns_page":best,"fits":fits,
        "prices_sha256":sha256_hex(&tab)}),
    )
}

fn exercise(p: &Plan, tree: &[Band], base: &[u8]) -> Result<Value> {
    let positions = tree
        .iter()
        .flat_map(|b| [b.at, b.at + b.len - 1])
        .chain([17, 64, 6249, 12482])
        .collect::<BTreeSet<_>>();
    let mut observations = vec![];
    for pos in positions {
        let literals: Vec<_> = (0..8).map(|i| base[12500 * i + pos as usize] ^ 1).collect();
        let report = fields::exercise(p, tree, base, pos, &literals)?;
        if report.before == report.after {
            return Err("changed field did not change root".into());
        }
        observations.push(report);
    }
    let covered: u32 = tree.iter().filter(|b| b.fits).map(|b| b.len).sum();
    Ok(json!({"tree":tree,"covered":covered,"checks":observations}))
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [data] = args.as_slice() else {
        return Err("usage: splice-fields DATA".into());
    };
    for file in ["model.out", "chronology.json", "schedule.out"] {
        let raw = fs::read(Path::new(data).join(file))?;
        if !std::str::from_utf8(NOTE)?.contains(&sha256_hex(&raw)) {
            return Err(format!("unbound diagnostic input {file}").into());
        }
    }
    let mut base = body(1);
    for i in 1..8 {
        base[12500 * i - 2..12500 * i + 1].copy_from_slice(b"aba");
    }
    let mut rows = vec![];
    for flight_ns in [0, 250, 1000, 5000] {
        let p = Plan {
            schema: "qoredb-goals/field-space/v1".into(),
            task: TaskKey::new("qoredb.multi-pb", "protected-edit-reuse"),
            records: 8,
            row_bytes: 12500,
            max_depth: 16,
            limit_ns: 13896,
            flight_ns,
        };
        let best = fields::search(&serde_json::to_vec(&p)?)?;
        let selected = exercise(&p, &best.tree, &base)?;
        if selected["covered"] != best.covered {
            return Err("unattained optimum".into());
        }
        rows.push(json!({"plan":p,"bound":best,"selected":selected,
            "whole":exercise(&p,&p.one(12500)?,&base)?,"header":exercise(&p,&p.one(64)?,&base)?}));
    }
    println!(
        "{}",
        json!({"schema":"qoredb-splice/fields/v1","qualification_evidence":false,
        "plan_sha256":sha256_hex(SPEC),"extension_sha256":sha256_hex(NOTE),
        "uniform":uniform()?,"rows":rows})
    );
    Ok(())
}
