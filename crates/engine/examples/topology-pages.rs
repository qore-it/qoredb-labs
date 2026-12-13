//! Topology 019 physical page probe: real bytes for four declared shapes and
//! four storage schemes, with bounded read-back and negative controls.
//!
//! Usage: `cargo run --release -p qoredb --example topology-pages -- FRESH_DIR`
//! prints one deterministic JSON object. The directory must not exist.

#![forbid(unsafe_code)]

#[path = "topology-pages/physical.rs"]
mod physical;
#[path = "topology-pages/plan.rs"]
mod plan;
#[path = "topology-pages/report.rs"]
mod report;
#[path = "topology-pages/scheme.rs"]
mod scheme;
#[path = "topology-pages/shapes.rs"]
mod shapes;
#[cfg(test)]
#[path = "topology-pages/tests.rs"]
mod tests;
#[path = "topology-pages/verify.rs"]
mod verify;

use std::fs;
use std::path::PathBuf;

fn main() {
    if let Err(err) = run() {
        eprintln!("topology-pages: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let root = match (args.next(), args.next()) {
        (Some(root), None) => PathBuf::from(root),
        _ => return Err("usage: topology-pages FRESH_DIR".into()),
    };
    if root.exists() {
        return Err(format!("refusing to clobber {}", root.display()));
    }
    fs::create_dir(&root).map_err(|err| format!("create {}: {err}", root.display()))?;

    let plan = plan::load()?;
    let mut row_list = Vec::with_capacity(shapes::SHAPES.len() * scheme::MODES.len());
    let mut shape_list = Vec::with_capacity(shapes::SHAPES.len());
    let mut controls = Vec::new();
    let mut verification = report::Verification::default();

    for shape in shapes::SHAPES {
        let source = shapes::Source::generate(shape);
        shape_list.push(report::shape_row(&source));
        for mode in scheme::MODES {
            let layout = scheme::build(&source, mode)?;
            let written = physical::write(&root, shape, mode, &layout)?;
            let store = physical::Store::open(&root, shape, mode, &written.locators_sha256)?;
            let mut outcome = verify::run(&store, &layout, &source, &written)?;
            verification.add(&outcome);
            row_list.push(report::row(&source, mode, &layout, &outcome, &written));
            controls.append(&mut outcome.controls);
        }
    }

    let comparison = report::comparison(&row_list);
    let constants = report::constants(&plan);
    let report = report::Report {
        schema: "qoredb-topology/pages/v1",
        task: plan.task,
        failure_family: plan.failure_family,
        qualification_evidence: false,
        plan_sha256: plan.sha256,
        plan_frozen_sha256: plan::FROZEN_PLAN_SHA256,
        plan_frozen: true,
        protocol_sha256: plan.protocol_sha256,
        constants,
        shapes: shape_list,
        rows: row_list,
        comparison,
        verification,
        controls,
    };
    let json = serde_json::to_string(&report)
        .map_err(|err| format!("serialize deterministic report: {err}"))?;
    println!("{json}");
    Ok(())
}
