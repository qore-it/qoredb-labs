//! Weave 025 physical two-run and interruption verifier.
#[path = "weave-files/changes.rs"]
mod changes;
#[path = "weave-files/controls.rs"]
mod controls;
#[path = "weave-files/directory.rs"]
mod directory;
#[path = "weave-files/model.rs"]
mod model;
#[path = "weave-files/physical.rs"]
mod physical;
#[path = "weave-files/plan.rs"]
mod plan;
#[path = "weave-files/report.rs"]
mod report;
#[path = "weave-files/store.rs"]
mod store;

use qoredb_goals::{
    canonical::sha256_hex,
    weave::{self, SHAPES},
};
use serde_json::json;
use std::{fs, path::Path, process::ExitCode};

const PLAN: &[u8] = include_bytes!("../../../../docs/research/weave-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/weave-protocol.md");
const COST: &[u8] = include_bytes!("../../../../docs/research/weave-cost.md");

type R<T> = Result<T, String>;

fn install(dir: &Path, frozen: &plan::Frozen, n: usize) -> R<()> {
    let mut runs = vec![];
    let mut dirs = vec![];
    for shape in SHAPES {
        let mut feed = model::Feed { runs: vec![] };
        for run in 0..n {
            let raw = store::read(&store::feed_path(dir, shape, run))?;
            feed.runs.push(model::decode(&raw)?);
        }
        feed.paths(shape)?;
        for (run, facts) in feed.runs.iter().enumerate() {
            let material = store::seal(shape, run, &frozen.plan, facts)?;
            let records =
                fs::read(store::records_path(dir, shape, run)).map_err(|e| e.to_string())?;
            if records != material.records
                || store::read(&store::side_path(dir, shape, run, "root"))? != material.root
            {
                return Err("run did not reproduce before selection".into());
            }
            let replay = fs::read(store::feed_path(dir, shape, run)).map_err(|e| e.to_string())?;
            runs.push(json!({
                "shape": shape,
                "run": run,
                "id": store::to_hex(&store::run_id(&frozen.plan, shape, run)),
                "root": store::to_hex(&material.root),
                "commitment": store::to_hex(&material.commitment),
                "feed_sha256": sha256_hex(&replay),
                "records_sha256": sha256_hex(&records),
            }));
        }
        let paths = directory::paths_of(&feed);
        let root = store::maps(dir, n as u64);
        for layout in weave::LAYOUTS {
            let placed = directory::write(&root, shape, layout, &paths, n)?;
            directory::Reader::open(&root, shape, layout, &placed, n)?;
            dirs.push(json!({
                "shape": shape,
                "layout": layout,
                "bytes": placed.bytes.len(),
                "pointers": placed.pointers.len(),
                "sizes": placed.sizes,
                "pages": placed.pages,
            }));
        }
    }
    let runs = serde_json::Value::Array(runs);
    let dirs = serde_json::Value::Array(dirs);
    store::write_generation(
        dir,
        n as u64,
        &frozen.plan,
        &frozen.protocol,
        &frozen.cost,
        &runs,
        &dirs,
    )?;
    Ok(())
}

fn build(data: &Path, dir: &Path) -> R<()> {
    let frozen = plan::check(data)?;
    store::prepare(dir)?;
    for shape in SHAPES {
        for (run, facts) in model::facts(shape, &frozen.plan)?.iter().enumerate() {
            store::write_feed(dir, shape, run, &model::encode(facts))?;
            let material = store::seal(shape, run, &frozen.plan, facts)?;
            store::write_run(
                dir,
                shape,
                run,
                &material,
                &store::run_id(&frozen.plan, shape, run),
            )?;
        }
    }
    install(dir, &frozen, 1)?;
    store::set_current(dir, 1)?;
    let mut evidence = store::spawn_interrupted_child(dir)?;
    if store::current(dir)?.0 != 1 {
        return Err("interruption replaced the selected generation".into());
    }
    store::open_generation(dir, 1)?;
    if store::open_generation(dir, 2).is_ok() {
        return Err("an unselected generation opened after interruption".into());
    }
    evidence["reopened_old"] = json!(true);
    let old = store::current(dir)?.1;
    install(dir, &frozen, 2)?;
    if store::current(dir)?.1 != old || !store::inventory(dir, 1)? || !store::inventory(dir, 2)? {
        return Err("old coverage lost during installation".into());
    }
    let unselected = store::open_generation(dir, 2).is_err();
    evidence["selected_during_install"] = json!(1);
    evidence["gen2_complete"] = json!(true);
    if !unselected {
        return Err("exposed staging".into());
    }
    evidence["old_pin"] = json!(old);
    evidence["unselected_rejected"] = json!(unselected);
    store::write_interrupt_evidence(dir, &evidence)?;
    store::set_current(dir, 2)?;
    let text = report::line(data, dir)?;
    let output = format!("{text}\n");
    fs::write(dir.join("physical.out"), &output).map_err(|e| e.to_string())?;
    print!("{output}");
    Ok(())
}

fn verify(data: &Path, dir: &Path) -> R<()> {
    let expected = store::read(&data.join("physical.out"))?;
    let actual = report::line(data, dir)?;
    if format!("{actual}\n").as_bytes() != expected
        || store::read(&dir.join("physical.out"))? != expected
    {
        return Err("physical.out does not match the read-only re-run".into());
    }
    println!("{}", json!({"ok": true, "sha256": sha256_hex(&expected)}));
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.as_slice() {
        [cmd, data, dir] if cmd == "build" => build(Path::new(data), Path::new(dir)),
        [cmd, data, dir] if cmd == "verify" => verify(Path::new(data), Path::new(dir)),
        [flag, dir] if flag == "--install-child" => store::install_child(Path::new(dir)),
        _ => Err("usage: weave-files build DATA FRESH_DIR | verify DATA DIR".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            println!("{}", json!({"ok": false, "error": error}));
            ExitCode::FAILURE
        }
    }
}
