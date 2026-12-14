//! Deterministic physical report, identical for build and verify.
use qoredb_goals::{
    canonical::canonical_json,
    weave::{self, SHAPES},
};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

use crate::{controls, directory, model, physical, plan, store};

pub type R<T> = Result<T, String>;
pub const SCHEMA: &str = "qoredb-weave/physical/v1";

#[derive(Serialize)]
pub struct Grid {
    pub shapes: Vec<&'static str>,
    pub layouts: Vec<&'static str>,
    pub physical_runs: u64,
    pub keys: u64,
    pub branches: u64,
    pub band: u64,
    pub record: u64,
    pub query: u64,
}

#[derive(Serialize)]
pub struct PageFit {
    pub runs: Vec<u64>,
    pub entries: u64,
    pub fit: bool,
}

#[derive(Serialize)]
pub struct Admission {
    pub paths: u64,
    pub clocks: u64,
    pub from_feed: bool,
}

#[derive(Serialize)]
pub struct Generations {
    pub selected: u64,
    pub retained: u64,
    pub retained_verified: bool,
    pub complete_unselected: bool,
    pub roots_unchanged: bool,
}

#[derive(Serialize)]
pub struct Report {
    pub schema: &'static str,
    pub qualification_evidence: bool,
    pub plan_sha256: String,
    pub protocol_sha256: String,
    pub cost_sha256: String,
    pub frozen_sha256: String,
    pub frozen_files: u64,
    pub grid: Grid,
    pub page_fit: PageFit,
    pub runs: Value,
    pub admission: Admission,
    pub cells: Vec<physical::Cell>,
    pub controls: controls::Controls,
    pub generations: Generations,
    pub ok: bool,
}

fn pages_of(dirs: &Value, shape: &str, layout: &str) -> R<Vec<String>> {
    let row = dirs
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|r| r["shape"] == shape && r["layout"] == layout)
        })
        .ok_or("missing directory summary")?;
    row["pages"]
        .as_array()
        .ok_or("missing page coverage")?
        .iter()
        .map(|p| {
            p.as_str()
                .map(str::to_string)
                .ok_or("bad page digest".into())
        })
        .collect()
}

pub fn collect(data: &Path, dir: &Path) -> R<Report> {
    let frozen = plan::check(data)?;
    let manifest = store::open_generation(dir, 2)?;
    let value = &manifest.value;
    let env = physical::Environment::load(dir, &SHAPES, value)?;
    let mut admission = Admission {
        paths: 0,
        clocks: 0,
        from_feed: true,
    };
    for (si, shape) in SHAPES.iter().enumerate() {
        let paths = env.feeds[si].paths(shape)?;
        admission.paths += paths.len() as u64;
        admission.clocks += paths.iter().map(|p| p.len() as u64).sum::<u64>();
    }
    let mut cells = vec![];
    for (si, shape) in SHAPES.iter().enumerate() {
        let paths = directory::paths_of(&env.feeds[si]);
        for layout in weave::LAYOUTS {
            let pages = pages_of(&value["directories"], shape, layout)?;
            let rebuilt = directory::expect(&paths, layout, model::RUNS)?;
            if rebuilt.pages != pages {
                return Err("stored directory differs from the feed rebuild".into());
            }
            let reader = directory::Reader::open(dir, shape, layout, &rebuilt, model::RUNS)?;
            if reader.sizes != rebuilt.sizes {
                return Err("stored routing entries differ from the feed rebuild".into());
            }
            cells.push(physical::cell(&env, si, layout, &reader, shape)?);
        }
    }
    let control = controls::audit(dir, &frozen.plan, &env, value, &SHAPES)?;
    let mut entries = 0u64;
    for (i, shape) in SHAPES.iter().enumerate() {
        let first = model::Feed {
            runs: vec![env.feeds[i].runs[0].clone()],
        };
        let paths = directory::paths_of(&first);
        for layout in weave::LAYOUTS {
            let expected = directory::expect(&paths, layout, 1)?;
            let old = directory::Reader::open(&store::maps(dir, 1), shape, layout, &expected, 1)?;
            entries += old.sizes.len() as u64;
        }
    }
    entries += cells
        .iter()
        .map(|c| c.entry_bytes.len() as u64)
        .sum::<u64>();
    let complete_unselected = control.complete_unselected;
    let gen1: Value =
        serde_json::from_slice(&store::generation_bytes(dir, 1)?).map_err(|e| e.to_string())?;
    let selected = store::current(dir)?.0;
    let expected_entries = (SHAPES.len() * weave::LAYOUTS.len() * weave::PATHS * 2) as u64;
    let report = Report {
        schema: SCHEMA,
        qualification_evidence: false,
        plan_sha256: store::to_hex(&frozen.plan),
        protocol_sha256: store::to_hex(&frozen.protocol),
        cost_sha256: store::to_hex(&frozen.cost),
        frozen_sha256: frozen.root,
        frozen_files: frozen.hashes.len() as u64,
        grid: Grid {
            shapes: SHAPES.to_vec(),
            layouts: weave::LAYOUTS.to_vec(),
            physical_runs: model::RUNS as u64,
            keys: model::KEYS as u64,
            branches: model::BRANCHES as u64,
            band: model::BAND as u64,
            record: 5120,
            query: 4096,
        },
        page_fit: PageFit {
            runs: vec![1, 2],
            entries,
            fit: entries == expected_entries,
        },
        runs: value["runs"].clone(),
        admission,
        cells,
        controls: control,
        generations: Generations {
            selected,
            retained: 1,
            retained_verified: store::inventory(dir, 1)?,
            complete_unselected,
            roots_unchanged: gen1["runs"].as_array().is_some_and(|old| {
                old.len() == 4
                    && old.iter().all(|r| {
                        r["run"] == 0
                            && value["runs"]
                                .as_array()
                                .is_some_and(|runs| runs.contains(r))
                    })
            }),
        },
        ok: select_ok(value, &env, dir)?,
    };
    if !report.ok
        || !report.page_fit.fit
        || !report.generations.roots_unchanged
        || !report.generations.retained_verified
        || !report.controls.valid()
    {
        return Err("failed serving or recovery control".into());
    }
    Ok(report)
}

fn select_ok(value: &Value, env: &physical::Environment, dir: &Path) -> R<bool> {
    let runs = value["runs"].as_array().ok_or("missing runs")?;
    let dirs = value["directories"].as_array().ok_or("missing dirs")?;
    let ok = runs.len() == SHAPES.len() * model::RUNS
        && dirs.len() == SHAPES.len() * weave::LAYOUTS.len()
        && store::current(dir)?.0 == 2
        && env.sources.len() == SHAPES.len()
        && store::inventory(dir, 1)?;
    Ok(ok)
}

pub fn line(data: &Path, dir: &Path) -> R<String> {
    canonical_json(&collect(data, dir)?).map_err(|e| e.to_string())
}
