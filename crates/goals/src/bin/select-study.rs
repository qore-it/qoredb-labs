//! Test temporal selection from a complete log or a protected immutable table.
#[path = "select-study/delta.rs"]
mod delta;
#[path = "select-study/disk.rs"]
mod disk;
#[path = "select-study/guards.rs"]
mod guards;
#[path = "select-study/history.rs"]
mod history;
#[path = "select-study/interrupt.rs"]
mod interrupt;
#[path = "select-study/probes.rs"]
mod probes;

use qoredb_goals::{
    canonical::sha256_hex,
    edge,
    temporal::{
        self, Fact, KEYS, LAYOUTS, SHAPES, index,
        reader::{Fence, Reader},
    },
};
use serde_json::{Value, json};
use std::{env, error::Error, fs, path::Path};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const PLAN: &[u8] = include_bytes!("../../../../docs/research/select-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/select-protocol.md");
const COST: &[u8] = include_bytes!("../../../../docs/research/select-cost.md");
const EXTENSION: &[u8] = include_bytes!("../../../../docs/research/select-compact.md");

fn study(data: &Path, dir: &Path, create: bool) -> Result<Value> {
    let spec: Value = serde_json::from_slice(PLAN)?;
    if spec["shapes"] != json!(SHAPES)
        || spec["layouts"] != json!(LAYOUTS)
        || sha256_hex(PLAN) != "a6ae217901f69cb8dae88bb1e7ea56570dea4394be63d8a418d22cc6e463f51d"
    {
        return Err("wrong selection grid".into());
    }
    for (path, field) in [
        ("edge.json", "edge_sha256"),
        ("canopy/records.bin", "records_sha256"),
        ("canopy/catalog.bin", "catalog_sha256"),
    ] {
        if spec[field] != sha256_hex(&fs::read(data.join(path))?) {
            return Err("wrong predecessor".into());
        }
    }
    if create {
        fs::create_dir(dir)?;
    }
    let mut cells = vec![];
    let mut blocked = vec![];
    for shape in SHAPES {
        let facts = temporal::original(shape);
        let mut sibling = None;
        for layout in LAYOUTS {
            if layout == "Formula" && !index::regular(shape, layout, &facts) {
                if index::make(shape, layout, &facts).is_ok() {
                    return Err("unchecked arithmetic accepted".into());
                }
                blocked.push(json!({"shape":shape,"fallback":"Switch","witness":history::mistake(shape,&facts)?}));
                continue;
            }
            let path = dir.join(format!("{shape}-{layout}"));
            let (meta, fence) = disk::place(&path, shape, layout, &facts, create)?;
            let outcomes = probes::points(&path, layout, &facts, fence)?;
            let history = history::exercise(&path, shape, layout, &facts, fence)?;
            let fingerprint = json!([meta["bodies"], outcomes["logical"], history["answers"]]);
            if sibling.as_ref().is_some_and(|old| old != &fingerprint) {
                return Err("layout changed logical results".into());
            }
            sibling = Some(fingerprint);
            cells.push(json!({"shape":shape,"layout":layout,"files":meta,"points":outcomes,"history":history}));
        }
    }
    if cells.len() != 19 || blocked.len() != 5 || fs::read_dir(dir)?.count() != 19 {
        return Err("missing temporal case".into());
    }
    Ok(
        json!({"schema":"qoredb-select/physical/v1","plan_sha256":sha256_hex(PLAN),
        "protocol_sha256":sha256_hex(PROTOCOL),"cost_sha256":sha256_hex(COST),"qualification_evidence":false,
        "rows":cells,"blocked":blocked}),
    )
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let report = match args.as_slice() {
        [cmd, data, dir] if cmd == "guards" => guards::test(Path::new(data), Path::new(dir))?,
        [cmd, data, dir] if cmd == "build" => study(Path::new(data), Path::new(dir), true)?,
        [cmd, data, dir] if cmd == "compact" || cmd == "audit-compact" => {
            delta::exercise(Path::new(data), Path::new(dir), cmd == "compact")?
        }
        [cmd, data, dir] if cmd == "verify" => {
            let expected = study(Path::new(data), Path::new(dir), false)?;
            let original = fs::read(Path::new(data).join("physical.out"))?;
            if format!("{expected}\n").as_bytes() != original {
                return Err("changed selection transcript".into());
            }
            json!({"ok":true,"schema":"qoredb-select/audit/v1","sha256":sha256_hex(&original)})
        }
        [cmd, data, dir] if cmd == "interrupt" || cmd == "audit-install" => {
            interrupt::exercise(Path::new(data), Path::new(dir), cmd == "interrupt")?
        }
        [cmd, dir, pin, stage] if cmd == "install" => {
            return interrupt::child(Path::new(dir), pin, stage);
        }
        _ => {
            return Err("usage: select-study build|verify|interrupt|audit-install|compact|audit-compact|guards DATA DIR".into());
        }
    };
    println!("{report}");
    Ok(())
}
