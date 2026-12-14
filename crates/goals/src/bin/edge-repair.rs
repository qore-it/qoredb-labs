//! Edge 023: physical Array8 repair and withdrawal trial for One-4608.
//!
//! The 25 guarded 4,608 B records and the 4,096 B directory packet are read
//! from the frozen fixture, re-encoded into two Array8 stripes, and recovered
//! only from the installed physical files. 019 equations and solvers are
//! reused; 019 files are not modified.

#[path = "edge-repair/t019.rs"]
pub mod t019;
pub use t019::{data, gf};

#[path = "edge-repair/api.rs"]
mod api;
#[path = "edge-repair/codes.rs"]
mod codes;
#[path = "edge-repair/direct.rs"]
mod direct;
#[path = "edge-repair/fence.rs"]
mod fence;
#[path = "edge-repair/interrupt.rs"]
mod interrupt;
#[path = "edge-repair/pairs.rs"]
mod pairs;
#[path = "edge-repair/records.rs"]
mod records;
#[path = "edge-repair/store.rs"]
mod store;
#[path = "edge-repair/verify.rs"]
mod verify;

use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::edge::{self, ENTRY};
use qoredb_goals::edge_space::{GUARD, WINDOW};
use serde_json::{Value, json};
use std::{env, error::Error, fs, path::Path};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

const PLAN: &str = "profile.frozen.json";
const PROTOCOL: &str = "protocol.frozen.md";
const COST: &str = "cost.frozen.md";
const RECORDS: usize = 25;

pub struct Frozen {
    pub plan_sha256: String,
    pub protocol_sha256: String,
    pub cost_sha256: String,
}

fn check(plan: &Value, name: &str, want: usize) -> Result<()> {
    let got = plan[name]
        .as_u64()
        .ok_or_else(|| format!("plan field {name} missing"))? as usize;
    if got != want {
        return Err(format!("plan {name} is {got}, protocol says {want}").into());
    }
    Ok(())
}

fn frozen(data: &Path) -> Result<Frozen> {
    let read = |name: &str| -> Result<Vec<u8>> { Ok(fs::read(data.join(name))?) };
    let plan_bytes = read(PLAN)?;
    let protocol_bytes = read(PROTOCOL)?;
    let cost_bytes = read(COST)?;
    let hashes = (
        sha256_hex(&plan_bytes),
        sha256_hex(&protocol_bytes),
        sha256_hex(&cost_bytes),
    );
    if hashes.0 != sha256_hex(include_bytes!("../../../../docs/research/edge-plan.json"))
        || hashes.1 != sha256_hex(include_bytes!("../../../../docs/research/edge-protocol.md"))
        || hashes.2 != sha256_hex(include_bytes!("../../../../docs/research/edge-cost.md"))
    {
        return Err("repair specifications are not the admitted inputs".into());
    }
    let manifest = String::from_utf8(read("frozen.sha256")?)?;
    let mut listed = Vec::new();
    for line in manifest.lines() {
        let mut fields = line.split_whitespace();
        if let (Some(digest), Some(name)) = (fields.next(), fields.next()) {
            listed.push((name.to_string(), digest.to_string()));
        }
    }
    for (name, digest) in [(PLAN, &hashes.0), (PROTOCOL, &hashes.1), (COST, &hashes.2)] {
        if !listed
            .iter()
            .any(|(file, value)| file == name && value == digest)
        {
            return Err(format!("{name} is not bound by frozen.sha256").into());
        }
    }
    let plan: Value = serde_json::from_slice(&plan_bytes)?;
    if plan["schema"] != json!("qoredb-edge/study/v1") {
        return Err("frozen plan schema changed".into());
    }
    check(&plan, "bytes", edge::BYTES)?;
    check(&plan, "window", WINDOW)?;
    check(&plan, "guards", GUARD)?;
    check(&plan, "locator", ENTRY)?;
    check(&plan, "bodies", edge::VIEWS)?;
    check(&plan, "page", 1024)?;
    check(&plan, "siblings", 8)?;
    check(&plan, "positions", 8)?;
    if !plan["slots"]
        .as_array()
        .is_some_and(|slots| slots.contains(&json!(4608)))
    {
        return Err("plan does not price the 4,608 B slot".into());
    }
    check(&plan["failures"], "sites", 8)?;
    check(&plan["failures"], "helpers", 6)?;
    check(&plan["failures"], "data", 5)?;
    check(&plan["failures"], "rows", 16)?;
    if edge::PAGES != RECORDS {
        return Err(format!("edge pages is {}, records are {RECORDS}", edge::PAGES).into());
    }
    Ok(Frozen {
        plan_sha256: hashes.0,
        protocol_sha256: hashes.1,
        cost_sha256: hashes.2,
    })
}

pub fn plan_report() -> Value {
    json!({
        "bodies": edge::VIEWS, "bytes": edge::BYTES, "window": WINDOW,
        "record": store::BUNDLE.physical(), "inner": store::BUNDLE.inner,
        "guards": GUARD, "locator": ENTRY, "records": RECORDS,
        "pages": edge::PAGES, "sites": codes::NODES, "data": codes::DATA_NODES,
        "helpers": codes::HELPERS, "rows": codes::ROWS,
        "slots": codes::SLOTS, "parity_slots": codes::PARITY
    })
}

fn study(data: &Path, fresh: &Path) -> Result<Value> {
    let frozen = frozen(data)?;
    let fixture = store::fixture(data)?;
    store::fresh(fresh)?;
    let clobber_refused = store::fresh(fresh).is_err();
    let bundle = store::build(store::BUNDLE, &fixture.bundle_inner)?;
    let directory = store::build(store::DIRECTORY, std::slice::from_ref(&fixture.directory))?;
    let stripes = [bundle, directory];
    let manifest = store::Manifest::new(&frozen, &stripes, &fixture)?;
    store::write(fresh, &stripes, &manifest)?;
    let manifest_bytes = fs::read(fresh.join("manifest.json"))?;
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
        json!({"stripe":"bundle","checked":codes::equation_count(store::BUNDLE),
            "failures":codes::equation_failures(&stripes[0])}),
        json!({"stripe":"directory","checked":codes::equation_count(store::DIRECTORY),
            "failures":codes::equation_failures(&stripes[1])}),
    ];
    if equations.iter().any(|row| row["failures"] != json!(0)) {
        return Err("a coded stripe does not satisfy the Array8 equations".into());
    }
    let mut ops = pairs::Ops::new();
    let rows = pairs::all(fresh, &stripes, &mut ops, &fixture.catalog)?;
    let ambiguity = pairs::ambiguity(&stripes[0])?;
    let locator = store::read_symbol(fresh, store::DIRECTORY, 0, 0)?;
    if locator != fixture.directory {
        return Err("the installed directory symbol differs from the input packet".into());
    }
    let mut records = Vec::with_capacity(RECORDS);
    for (slot, expected) in fixture.bundle_inner.iter().enumerate() {
        let inner =
            store::read_symbol(fresh, store::BUNDLE, slot / codes::ROWS, slot % codes::ROWS)?;
        if inner != *expected {
            return Err(format!("installed record {slot} differs from the fixture").into());
        }
        records.push(inner);
    }
    let pages = api::verify(&records, &locator, &fixture.catalog)?;
    pairs::isolate(fresh, &stripes, 0, 1)?;
    let pending = interrupt::exercise(
        fresh,
        &stripes[0],
        &locator,
        &fixture.catalog,
        &frozen,
        &sha256_hex(&manifest_bytes),
    );
    pairs::restore(fresh, &stripes, 0, 1)?;
    let interruption = pending?;
    if rows
        .iter()
        .any(|r| r["served_sha256"] != pages["stream_sha256"])
    {
        return Err("degraded views disagree with the installed cut".into());
    }
    let counts = pairs::counts(&rows, &pages, &interruption, &stripes);
    let span = pairs::four_helper_floor(&ops);
    let stripe_check = |check: &dyn Fn(&Value) -> bool| {
        rows.iter().all(|row| {
            ["bundle", "directory"]
                .iter()
                .all(|name| check(&row["stripes"][name]))
        })
    };
    let symbol_checks = stripe_check(&|stripe| stripe["symbol_checks"] == json!(codes::SLOTS));
    let point_six = stripe_check(&|stripe| {
        stripe["point_reads"].as_u64() == Some(stripe["point_symbols"].as_u64().unwrap_or(0) * 6)
    });
    let repair_rows = stripe_check(&|stripe| stripe["repair_reads"] == json!(codes::HELPERS * 8));
    let five_helper = stripe_check(&|stripe| {
        stripe["fallback_subsets"] == json!(codes::HELPERS)
            && stripe["fallback_reads"] == json!(codes::HELPERS * 5 * codes::ROWS)
    });
    let ambiguity_ok = ambiguity.iter().all(|row| {
        row["kernel_dim"].as_u64().unwrap_or(0) > 0
            && row["second_is_codeword"] == json!(true)
            && row["surviving_bytes_equal"] == json!(true)
    });
    let interrupted_ok = [
        "incomplete_install_rejected",
        "wrong_generation_rejected",
        "corrupt_pending_rejected",
        "revoked_refused",
        "authorized_ok",
        "restored",
    ]
    .iter()
    .all(|key| interruption[key] == json!(true))
        && interruption["first_signal"] == json!(9);
    let report = json!({
        "schema": "qoredb-edge/repair/v1",
        "qualification_evidence": false,
        "plan_sha256": frozen.plan_sha256,
        "protocol_sha256": frozen.protocol_sha256,
        "cost_sha256": frozen.cost_sha256,
        "plan": plan_report(),
        "fixture": fixture.report(),
        "stripes": {
            "bundle": store::report(&stripes[0], &fixture, store::BUNDLE),
            "directory": store::report(&stripes[1], &fixture, store::DIRECTORY)
        },
        "manifest": {
            "sha256": sha256_hex(&manifest_bytes),
            "bytes": manifest_bytes.len()
        },
        "installed_symbols": installed,
        "equations": equations,
        "span_floor": {
            "checks": codes::NODES * codes::ROWS,
            "four_helpers_rejected": span
        },
        "rows": rows,
        "ambiguity": ambiguity,
        "pages": pages,
        "interruption": interruption,
        "counts": counts,
        "controls": {
            "clobber_refused": clobber_refused,
            "input_guards_verified": fixture.bundle_inner.len() == RECORDS
                && fixture.bundle_guard_sha256.len() == RECORDS,
            "installed_guards_checked": installed == 2 * codes::NODES * codes::ROWS,
            "equations_hold": equations.iter().all(|row| row["failures"] == json!(0)),
            "direct_symbols_checked": symbol_checks,
            "point_reads_are_six": point_six,
            "node_repaired_from_eight_rows": repair_rows,
            "five_helper_fallback": five_helper,
            "four_helper_span_rejected": span == codes::NODES * codes::ROWS,
            "paired_four_site_ambiguity": ambiguity_ok,
            "revoked_scope_refused": pages["revoked_refused"] == json!(true),
            "cold_miss_scope_checked": pages["cold_miss_scope_checked"] == json!(true),
            "withheld_zone_unread": rows.iter().all(|row| row["restored"] == json!(true)),
            "interrupted_install_rejected": interrupted_ok,
            "wrong_generation_rejected": interruption["wrong_generation_rejected"] == json!(true),
            "corrupt_pending_rejected": interruption["corrupt_pending_rejected"] == json!(true)
        },
        "limits": [
            "logical record reads and charged guard bytes, not measured device seeks or latency",
            "one filesystem; no independent media, host or multi-zone failure",
            "generated background slots fill the unused data coordinates; they are not owner data",
            "exact recovered bytes are not authorization to serve, a vote or a distributed commit",
            "the revoked-scope arm models a withdrawn grant, not a real authority service",
            "costs exclude CPU, billing, energy, cache contention and shared-pool repair"
        ]
    });
    if !report["controls"]
        .as_object()
        .is_some_and(|c| c.values().all(|v| v == true))
    {
        return Err("one or more repair controls failed".into());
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
        [mode, data, dir] if mode=="direct" => direct::run(Path::new(data),Path::new(dir),true),
        [mode, data, dir] if mode=="audit-direct" => direct::run(Path::new(data),Path::new(dir),false),
        [mode, root, pin] if mode == "install" => interrupt::child(Path::new(root), pin),
        _ => Err(
            "usage: edge-repair DATA FRESH_DIR | verify DATA DIR | direct DATA FRESH | audit-direct DATA DIR | install ROOT CASE_SHA256".into(),
        ),
    }
}
