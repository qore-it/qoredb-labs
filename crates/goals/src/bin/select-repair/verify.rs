//! Read-only re-derivation of the trial from the frozen inputs and the files.

use crate::{CONTROLS, codes, frozen, inputs, manifest, pairs, plan_report, store};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn fail<T>(message: impl Into<String>) -> Result<T> {
    Err(Box::<dyn std::error::Error>::from(message.into()))
}

fn same(report: &Value, key: &str, rebuilt: &Value) -> Result<()> {
    if report[key] != *rebuilt {
        return fail(format!("{key} is not reproduced by the physical files"));
    }
    Ok(())
}

fn check(data: &Path, dir: &Path) -> Result<Value> {
    let frozen = frozen()?;
    let bytes = fs::read(dir.join("repair.json"))?;
    if bytes.is_empty()
        || bytes
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .count()
            != 1
    {
        return fail("repair.json is not one line");
    }
    let report: Value = serde_json::from_slice(&bytes)?;
    if report["schema"] != json!("qoredb-select/repair/v1")
        || report["qualification_evidence"] != json!(false)
        || report["plan_sha256"] != json!(frozen.plan_sha256)
        || report["protocol_sha256"] != json!(frozen.protocol_sha256)
        || report["cost_sha256"] != json!(frozen.cost_sha256)
    {
        return fail("the report header or frozen digests changed");
    }
    let fixture = inputs::read(data, &frozen.plan_records_sha256)?;
    crate::selection::admit(data, &fixture)?;
    same(&report, "plan", &plan_report())?;
    same(&report, "inputs", &fixture.report())?;

    let data_stripe = store::build(store::DATA, &fixture.data)?;
    let aux_stripe = store::build(store::AUX, &fixture.aux)?;
    let stripes = [data_stripe, aux_stripe];
    let manifest = manifest::Manifest::new(&frozen, &stripes, &fixture)?;
    let manifest_bytes = fs::read(dir.join("manifest.json"))?;
    if manifest_bytes != serde_json::to_vec(&manifest)? {
        return fail("manifest.json does not match the rebuilt manifest");
    }
    if report["manifest"]["schema"] != json!(manifest.schema)
        || report["manifest"]["sha256"] != json!(sha256_hex(&manifest_bytes))
        || report["manifest"]["bytes"] != json!(manifest_bytes.len())
        || report["manifest"]["root_sha256"] != json!(manifest.root_sha256)
    {
        return fail("the manifest binding changed");
    }

    let mut installed = 0usize;
    for stripe in &stripes {
        for node in 0..codes::NODES {
            for row in 0..codes::ROWS {
                let physical = fs::read(store::symbol_path(dir, stripe.shape, node, row))?;
                if physical != store::record(stripe.shape, node, row, stripe.symbol(node, row)) {
                    return fail(format!(
                        "{} {node}/{row} differs from the coded bytes",
                        stripe.shape.name
                    ));
                }
                let payload = store::read_symbol(dir, stripe.shape, node, row)?;
                manifest.check(stripe.shape.name, node, row, &payload)?;
                installed += 1;
            }
        }
    }
    if report["installed_symbols"] != json!(installed)
        || installed != 2 * codes::NODES * codes::ROWS
    {
        return fail("the installed symbol count changed");
    }
    same(&report["stripes"], "data", &store::report(&stripes[0]))?;
    same(&report["stripes"], "aux", &store::report(&stripes[1]))?;
    same(
        &report,
        "equations",
        &json!([
            {"stripe": "data", "checked": codes::equation_count(stripes[0].shape),
                "failures": codes::equation_failures(&stripes[0])},
            {"stripe": "aux", "checked": codes::equation_count(stripes[1].shape),
                "failures": codes::equation_failures(&stripes[1])}
        ]),
    )?;

    let rows = report["rows"].as_array().ok_or("missing rows")?;
    if rows.len() != codes::NODES * (codes::NODES - 1) {
        return fail("the pair matrix is not 56 rows");
    }
    let sources = [fixture.data.clone(), fixture.aux.clone()];
    let shapes = [stripes[0].shape, stripes[1].shape];
    let mut ops = pairs::NodeOps::new();
    let mut index = 0usize;
    for lost in 0..codes::NODES {
        for skip in 0..codes::NODES {
            if lost == skip {
                continue;
            }
            let mut reader =
                pairs::Reader::new(dir, shapes, [Some((lost, skip)), Some((lost, skip))]);
            let rebuilt = pairs::measure(
                &stripes,
                &sources,
                lost,
                skip,
                &mut ops,
                &mut reader,
                Some(&fixture.anchor),
            )?;
            if rebuilt != rows[index] {
                return fail(format!("pair {lost}/{skip} is not reproduced"));
            }
            index += 1;
        }
    }
    same(
        &report,
        "span",
        &json!({
            "checks": codes::NODES * codes::ROWS,
            "four_helpers_rejected": ops.four_helper_floor()
        }),
    )?;
    let counts = pairs::counts(rows, &fixture, &stripes);
    same(&report, "counts", &counts)?;
    same(
        &report,
        "limits",
        &json!(pairs::limits(ops.four_helper_floor(), &fixture, &stripes)),
    )?;
    let controls = report["controls"].as_object().ok_or("missing controls")?;
    let names: Vec<&str> = controls.keys().map(String::as_str).collect();
    if names.as_slice() != CONTROLS || controls.values().any(|value| value != &json!(true)) {
        return fail("a control is missing, renamed or no longer holds");
    }
    if fs::read(data.join("repair.out"))? != format!("{report}\n").as_bytes() {
        return fail("published repair transcript does not match installed evidence");
    }
    Ok(json!({
        "stripes": 2,
        "installed_symbols": installed,
        "pairs": rows.len(),
        "symbols_checked": counts["symbols_checked"],
        "charged_reads": counts["charged_reads"],
        "charged_bytes": counts["charged_bytes"],
        "stripe_stored_bytes": counts["stripe_stored_bytes"],
        "data_records": counts["data_records"],
        "aux_origins": counts["aux_origins"],
        "index_pages": counts["index_pages"]
    }))
}

pub fn run(data: &Path, dir: &Path) -> Result<()> {
    match check(data, dir) {
        Ok(counts) => {
            println!(
                "{}",
                json!({"schema": "qoredb-select/repair/verify/v1", "ok": true, "counts": counts})
            );
            Ok(())
        }
        Err(error) => {
            println!(
                "{}",
                json!({"schema": "qoredb-select/repair/verify/v1", "ok": false,
                    "error": error.to_string()})
            );
            std::process::exit(1);
        }
    }
}
