//! Read-only re-derivation of the trial from the fixture and installed files.

use crate::codes;
use crate::{api, frozen, interrupt, pairs, store};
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
    let frozen = frozen(data)?;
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
    if report["schema"] != json!("qoredb-edge/repair/v1")
        || report["qualification_evidence"] != json!(false)
        || report["plan_sha256"] != json!(frozen.plan_sha256)
        || report["protocol_sha256"] != json!(frozen.protocol_sha256)
        || report["cost_sha256"] != json!(frozen.cost_sha256)
    {
        return fail("the report header or frozen digests changed");
    }
    let fixture = store::fixture(data)?;
    same(&report, "plan", &crate::plan_report())?;
    same(&report, "fixture", &fixture.report())?;
    let bundle = store::build(store::BUNDLE, &fixture.bundle_inner)?;
    let directory = store::build(store::DIRECTORY, std::slice::from_ref(&fixture.directory))?;
    let stripes = [bundle, directory];
    let manifest = store::Manifest::new(&frozen, &stripes, &fixture)?;
    let manifest_bytes = fs::read(dir.join("manifest.json"))?;
    if manifest_bytes != serde_json::to_vec(&manifest)? {
        return fail("manifest.json does not match the rebuilt manifest");
    }
    if report["manifest"]["sha256"] != json!(sha256_hex(&manifest_bytes)) {
        return fail("the manifest digest changed");
    }
    same(
        &report["stripes"],
        "bundle",
        &store::report(&stripes[0], &fixture, store::BUNDLE),
    )?;
    same(
        &report["stripes"],
        "directory",
        &store::report(&stripes[1], &fixture, store::DIRECTORY),
    )?;
    let mut physical_symbols = 0usize;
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
                physical_symbols += 1;
            }
        }
    }
    if report["installed_symbols"] != json!(physical_symbols)
        || physical_symbols != 2 * codes::NODES * codes::ROWS
    {
        return fail("the installed symbol count changed");
    }
    let equations = json!([
        {"stripe":"bundle","checked":codes::equation_count(store::BUNDLE),
            "failures":codes::equation_failures(&stripes[0])},
        {"stripe":"directory","checked":codes::equation_count(store::DIRECTORY),
            "failures":codes::equation_failures(&stripes[1])}
    ]);
    same(&report, "equations", &equations)?;
    let locator = store::read_symbol(dir, store::DIRECTORY, 0, 0)?;
    if locator != fixture.directory {
        return fail("the installed directory symbol is not the input packet");
    }
    let mut records = Vec::with_capacity(store::RECORDS);
    for (slot, expected) in fixture.bundle_inner.iter().enumerate() {
        let inner = store::read_symbol(dir, store::BUNDLE, slot / codes::ROWS, slot % codes::ROWS)?;
        if inner != *expected {
            return fail(format!("installed record {slot} differs"));
        }
        records.push(inner);
    }
    let pages = api::verify(&records, &locator, &fixture.catalog)?;
    same(&report, "pages", &pages)?;

    let rows = report["rows"].as_array().ok_or("missing rows")?;
    if rows.len() != codes::NODES * (codes::NODES - 1) {
        return fail("the pair matrix is not 56 rows");
    }
    let mut ops = pairs::Ops::new();
    let mut index = 0usize;
    for lost in 0..codes::NODES {
        for skip in 0..codes::NODES {
            if lost == skip {
                continue;
            }
            let mut reader = pairs::Reader::new(
                dir,
                [store::BUNDLE, store::DIRECTORY],
                [Some((lost, skip)), Some((lost, skip))],
            );
            let rebuilt = pairs::measure(
                &stripes,
                lost,
                skip,
                &mut ops,
                &mut reader,
                &fixture.catalog,
            )?;
            if rebuilt != rows[index] || rebuilt["served_sha256"] != pages["stream_sha256"] {
                return fail(format!("pair {lost}/{skip} is not reproduced"));
            }
            index += 1;
        }
    }
    same(&report, "ambiguity", &json!(pairs::ambiguity(&stripes[0])?))?;
    same(
        &report,
        "span_floor",
        &json!({"checks": codes::NODES * codes::ROWS,
            "four_helpers_rejected": pairs::four_helper_floor(&ops)}),
    )?;
    let interruption = interrupt::audit(dir, &stripes[0], &locator, &fixture.catalog)?;
    if interruption != report["interruption"] {
        return fail("changed interrupted-install evidence");
    }
    for key in [
        "digests",
        "done_sha256",
        "revoked_calls",
        "revoked_refused",
        "authorized_calls",
        "authorized_ok",
        "interim_revoked_calls",
        "interim_authorized_calls",
        "restored",
    ] {
        if interruption[key] != report["interruption"][key] {
            return fail(format!("interruption {key} is not reproduced"));
        }
    }
    let pending_digest = sha256_hex(&fs::read(dir.join("interrupt/install/packet-5"))?);
    if report["interruption"]["boundary"]["pending_sha256"] != json!(pending_digest) {
        return fail("the boundary packet digest changed");
    }
    if report["interruption"]["first_signal"] != json!(9)
        || report["interruption"]["boundary"]["installed_rows"] != json!(5)
        || report["interruption"]["incomplete_install_rejected"] != json!(true)
        || report["interruption"]["wrong_generation_rejected"] != json!(true)
        || report["interruption"]["corrupt_pending_rejected"] != json!(true)
    {
        return fail("the interruption boundary or refusals changed");
    }
    let controls = report["controls"].as_object().ok_or("missing controls")?;
    if controls.len() != 16 || controls.values().any(|value| value != &json!(true)) {
        return fail("a control no longer holds");
    }
    let counts = pairs::counts(
        rows,
        &pages,
        &json!({"revoked_calls": interruption["revoked_calls"],
            "authorized_calls": interruption["authorized_calls"]}),
        &stripes,
    );
    same(&report, "counts", &counts)?;
    Ok(json!({
        "stripes": 2,
        "installed_symbols": 2 * codes::NODES * codes::ROWS,
        "pairs": rows.len(),
        "systematic_symbols": counts["systematic_symbols"],
        "pages": pages["authorized_ok"],
        "page_calls": pages["authorized_calls"],
        "revoked_calls": pages["revoked_calls"],
        "interrupt_revoked_calls": interruption["revoked_calls"],
        "charged_bytes": counts["charged_bytes"],
        "api_record_reads": counts["api_record_reads"],
        "total_charged_bytes": counts["total_charged_bytes"]
    }))
}

pub fn run(data: &Path, dir: &Path) -> Result<()> {
    match check(data, dir) {
        Ok(counts) => {
            println!(
                "{}",
                json!({"schema":"qoredb-edge/repair/verify/v1","ok":true,"counts":counts})
            );
            Ok(())
        }
        Err(error) => {
            println!(
                "{}",
                json!({"schema":"qoredb-edge/repair/verify/v1","ok":false,
                    "error":error.to_string()})
            );
            std::process::exit(1);
        }
    }
}
