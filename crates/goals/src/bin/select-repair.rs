//! Exercise one interleaved data stripe and the protected routing and replay maps.

#[path = "select-repair/t024.rs"]
pub mod t024;
pub use t024::{code, data, gf};

#[path = "select-repair/codes.rs"]
mod codes;
#[path = "select-repair/inputs.rs"]
mod inputs;
#[path = "select-repair/manifest.rs"]
mod manifest;
#[path = "select-repair/pairs.rs"]
mod pairs;
#[path = "select-repair/selection.rs"]
mod selection;
#[path = "select-repair/store.rs"]
mod store;
#[path = "select-repair/verify.rs"]
mod verify;

use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::edge_space::GUARD;
use serde_json::{Value, json};
use std::{env, error::Error, path::Path};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

const PLAN_SHA: &str = "a6ae217901f69cb8dae88bb1e7ea56570dea4394be63d8a418d22cc6e463f51d";
const PROTOCOL_SHA: &str = "5fc1f6d8d9faf6c25d9f8b598e3e9265ba0b72952019fc1eb22a7b21b8a93362";
const COST_SHA: &str = "c133ea1b89b5f9cab431818a4dfbd077ca225fd4eb8e4c4568211146131db212";

/// Exact control set; `verify` refuses a report that drops or renames one.
pub const CONTROLS: &[&str] = &[
    "all_pairs",
    "anchor_read",
    "aux_origins_cover_index_and_feed",
    "clobber_refused",
    "direct_and_degraded",
    "direct_symbols_verified",
    "equations_hold",
    "every_missing_node_recovered",
    "fallback_reads_are_eighty",
    "fallback_recovered",
    "feed_five_pages",
    "four_helpers_rejected_every_row",
    "index_aligned",
    "input_guards_verified",
    "installed_symbols_checked",
    "manifest_root_bound_to_anchor",
    "no_absent_zone_read",
    "node_reads_are_forty_eight",
    "padding_distinct",
    "point_reads_are_six",
    "recovered_stream_matches_origin",
    "seen_storage_shape",
    "two_degraded_nodes",
];

pub struct Frozen {
    pub plan_sha256: String,
    pub protocol_sha256: String,
    pub cost_sha256: String,
    pub plan_records_sha256: String,
}

fn number(plan: &Value, name: &str, want: usize) -> Result<()> {
    let got = plan[name]
        .as_u64()
        .ok_or_else(|| format!("plan field {name} missing"))? as usize;
    if got != want {
        return Err(format!("plan {name} is {got}, protocol says {want}").into());
    }
    Ok(())
}

fn frozen() -> Result<Frozen> {
    let plan_bytes = include_bytes!("../../../../docs/research/select-plan.json");
    let protocol_bytes = include_bytes!("../../../../docs/research/select-protocol.md");
    let cost_bytes = include_bytes!("../../../../docs/research/select-cost.md");
    let plan_sha256 = sha256_hex(plan_bytes);
    let protocol_sha256 = sha256_hex(protocol_bytes);
    let cost_sha256 = sha256_hex(cost_bytes);
    if plan_sha256 != PLAN_SHA {
        return Err("select-plan.json is not the frozen profile".into());
    }
    if protocol_sha256 != PROTOCOL_SHA || cost_sha256 != COST_SHA {
        return Err("the protocol or cost document changed after freezing".into());
    }
    let plan: Value = serde_json::from_slice(plan_bytes)?;
    if plan["schema"] != json!("qoredb-select/study/v1") {
        return Err("frozen plan schema changed".into());
    }
    number(&plan, "record_bytes", inputs::RECORD_BYTES)?;
    number(&plan, "window_bytes", inputs::INDEX_PAGE)?;
    number(&plan, "keys", 16)?;
    number(&plan, "bands", 4)?;
    number(&plan, "views", 9)?;
    number(&plan, "branches", 3)?;
    number(&plan, "cut", 18)?;
    number(&plan, "table_bytes", 352)?;
    number(&plan, "descriptor_bytes", 32)?;
    number(&plan, "segment_bytes", 16)?;
    number(&plan, "positions", 8)?;
    let shapes = plan["shapes"].as_array().ok_or("plan has no shape list")?;
    if !shapes.contains(&json!("Corrections")) {
        return Err("the frozen profile does not admit the Corrections family".into());
    }
    let layouts = plan["layouts"]
        .as_array()
        .ok_or("plan has no layout list")?;
    if !layouts.contains(&json!("Switch")) || !layouts.contains(&json!("Log")) {
        return Err("the frozen profile does not admit the Switch or Log layout".into());
    }
    let plan_records_sha256 = plan["records_sha256"]
        .as_str()
        .ok_or("plan has no records digest")?
        .to_string();
    Ok(Frozen {
        plan_sha256,
        protocol_sha256,
        cost_sha256,
        plan_records_sha256,
    })
}

pub fn plan_report() -> Value {
    json!({
        "records": inputs::RECORDS,
        "stripes": inputs::STRIPES,
        "stripe_slots": codes::SLOTS,
        "record_bytes": inputs::RECORD_BYTES,
        "inner": inputs::INNER,
        "guard": GUARD,
        "window": inputs::INDEX_PAGE,
        "feed_pages": inputs::FEED_PAGES,
        "nodes": codes::NODES,
        "rows": codes::ROWS,
        "data_slots": codes::SLOTS,
        "parity_slots": codes::PARITY,
        "helpers": codes::HELPERS,
        "selected_records": (0..codes::SLOTS).map(inputs::physical).collect::<Vec<_>>()
    })
}

fn study(data: &Path, fresh: &Path) -> Result<Value> {
    let frozen = frozen()?;
    let fixture = inputs::read(data, &frozen.plan_records_sha256)?;
    selection::admit(data, &fixture)?;
    store::fresh(fresh)?;
    let clobber_refused = store::fresh(fresh).is_err();
    let data_stripe = store::build(store::DATA, &fixture.data)?;
    let aux_stripe = store::build(store::AUX, &fixture.aux)?;
    let stripes = [data_stripe, aux_stripe];
    let manifest = manifest::Manifest::new(&frozen, &stripes, &fixture)?;
    store::install(fresh, &stripes)?;
    let manifest_bytes = serde_json::to_vec(&manifest)?;
    store::put(&fresh.join("manifest.json"), &manifest_bytes)?;
    store::sync_dir(fresh)?;

    let mut installed = 0usize;
    for stripe in &stripes {
        for node in 0..codes::NODES {
            for row in 0..codes::ROWS {
                if store::read_symbol(fresh, stripe.shape, node, row)? != *stripe.symbol(node, row)
                {
                    return Err(
                        format!("installed {} {node}/{row} differs", stripe.shape.name).into(),
                    );
                }
                installed += 1;
            }
        }
    }
    let equations = [
        json!({"stripe": "data", "checked": codes::equation_count(stripes[0].shape),
            "failures": codes::equation_failures(&stripes[0])}),
        json!({"stripe": "aux", "checked": codes::equation_count(stripes[1].shape),
            "failures": codes::equation_failures(&stripes[1])}),
    ];
    if equations.iter().any(|row| row["failures"] != json!(0)) {
        return Err("a coded stripe does not satisfy the Array8 equations".into());
    }
    let sources = [fixture.data.clone(), fixture.aux.clone()];
    let mut ops = pairs::NodeOps::new();
    let rows = pairs::all(fresh, &stripes, &sources, &mut ops, &fixture.anchor)?;
    let floor = ops.four_helper_floor();
    let counts = pairs::counts(&rows, &fixture, &stripes);
    let streams = rows.iter().all(|row| {
        ["data", "aux"].iter().all(|name| {
            let stripe = &row["stripes"][name];
            stripe["recovered_sha256"] == stripe["origin_sha256"]
                && stripe["verified"] == json!(true)
        })
    });
    let limits = pairs::limits(floor, &fixture, &stripes);
    let report = json!({
        "schema": "qoredb-select/repair/v1",
        "qualification_evidence": false,
        "plan_sha256": frozen.plan_sha256,
        "protocol_sha256": frozen.protocol_sha256,
        "cost_sha256": frozen.cost_sha256,
        "plan": plan_report(),
        "inputs": fixture.report(),
        "stripes": {
            "data": store::report(&stripes[0]),
            "aux": store::report(&stripes[1])
        },
        "manifest": {
            "schema": manifest.schema,
            "sha256": sha256_hex(&manifest_bytes),
            "bytes": manifest_bytes.len(),
            "root_sha256": manifest.root_sha256
        },
        "installed_symbols": installed,
        "equations": equations,
        "span": {
            "checks": codes::NODES * codes::ROWS,
            "four_helpers_rejected": floor
        },
        "rows": rows,
        "counts": counts,
        "controls": {
            "clobber_refused": clobber_refused,
            "input_guards_verified": fixture.records_verified == inputs::RECORDS,
            "seen_storage_shape": inputs::RECORDS == inputs::STRIPES * codes::SLOTS
                && fixture.data.len() == codes::SLOTS,
            "index_aligned": fixture.index_pages > 0
                && fixture.index_bytes == fixture.index_pages * inputs::INDEX_PAGE,
            "feed_five_pages": fixture.feed.len() == inputs::FEED_PAGES,
            "anchor_read": !fixture.anchor.is_empty(),
            "aux_origins_cover_index_and_feed": fixture.aux.len()
                == fixture.index_pages + inputs::FEED_PAGES,
            "padding_distinct": store::report(&stripes[1])["padding_distinct"] == json!(true),
            "equations_hold": equations.iter().all(|row| row["failures"] == json!(0)),
            "installed_symbols_checked": installed == 2 * codes::NODES * codes::ROWS,
            "all_pairs": rows.len() == codes::NODES * (codes::NODES - 1),
            "direct_and_degraded": rows.iter().all(|row| {
                row["direct_symbols"].as_u64().unwrap_or(0)
                    + row["degraded_symbols"].as_u64().unwrap_or(0)
                    == 2 * codes::SLOTS as u64
            }),
            "two_degraded_nodes": rows
                .iter()
                .all(|row| row["degraded_nodes"] == json!(2)),
            "direct_symbols_verified": rows.iter().all(|row| {
                ["data", "aux"].iter().all(|name| {
                    let stripe = &row["stripes"][name];
                    stripe["direct_symbols"].as_u64().unwrap_or(0)
                        + stripe["point_symbols"].as_u64().unwrap_or(0)
                        == codes::SLOTS as u64
                })
            }),
            "point_reads_are_six": rows.iter().all(|row| {
                ["data", "aux"].iter().all(|name| {
                    let stripe = &row["stripes"][name];
                    stripe["point_reads"].as_u64()
                        == Some(stripe["point_symbols"].as_u64().unwrap_or(0) * codes::HELPERS as u64)
                })
            }),
            "node_reads_are_forty_eight": rows.iter().all(|row| {
                ["data", "aux"].iter().all(|name| {
                    row["stripes"][name]["node_reads"]
                        == json!((2 * codes::HELPERS * 8) as u64)
                })
            }),
            "fallback_reads_are_eighty": rows.iter().all(|row| {
                ["data", "aux"].iter().all(|name| {
                    row["stripes"][name]["fallback_reads"]
                        == json!((codes::HELPERS * 5 * codes::ROWS) as u64)
                })
            }),
            "every_missing_node_recovered": rows.iter().all(|row| {
                ["data", "aux"].iter().all(|name| {
                    row["stripes"][name]["node_recovered"] == json!(2 * codes::ROWS as u64)
                })
            }),
            "fallback_recovered": rows.iter().all(|row| {
                ["data", "aux"].iter().all(|name| {
                    row["stripes"][name]["fallback_recovered"]
                        == json!((codes::HELPERS * codes::ROWS) as u64)
                })
            }),
            "recovered_stream_matches_origin": streams,
            "no_absent_zone_read": rows
                .iter()
                .all(|row| row["absent_zones_refused"] == json!(true)),
            "four_helpers_rejected_every_row": floor == codes::NODES * codes::ROWS,
            "manifest_root_bound_to_anchor": manifest.root_sha256
                == manifest::root_sha256(&fixture.anchor_sha256, &stripes)
        },
        "limits": limits
    });
    if !report["controls"]
        .as_object()
        .is_some_and(|controls| controls.values().all(|value| value == true))
    {
        let failed: Vec<&str> = report["controls"]
            .as_object()
            .map(|controls| {
                controls
                    .iter()
                    .filter(|(_, value)| *value != &json!(true))
                    .map(|(name, _)| name.as_str())
                    .collect()
            })
            .unwrap_or_default();
        return Err(format!("replacement controls failed: {failed:?}").into());
    }
    let names: Vec<&str> = report["controls"]
        .as_object()
        .map(|controls| controls.keys().map(String::as_str).collect())
        .unwrap_or_default();
    if names.as_slice() != CONTROLS {
        return Err(format!("control set {names:?} is not the declared {CONTROLS:?}").into());
    }
    let bytes = serde_json::to_vec(&report)?;
    store::put(&fresh.join("repair.json"), &bytes)?;
    store::sync_dir(fresh)?;
    println!("{}", String::from_utf8(bytes)?);
    Ok(report)
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [data, fresh] => {
            study(Path::new(data), Path::new(fresh))?;
            Ok(())
        }
        [mode, data, dir] if mode == "verify" => verify::run(Path::new(data), Path::new(dir)),
        _ => Err("usage: select-repair DATA FRESH_DIR | verify DATA DIR".into()),
    }
}
