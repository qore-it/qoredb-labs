//! Splice 022: physical Log/Tree/Image recovery of a genuinely late edit.

#[path = "splice-recovery/controls.rs"]
mod controls;
#[path = "splice-recovery/driver.rs"]
mod driver;
#[path = "splice-recovery/guard.rs"]
mod guard;
#[path = "splice-recovery/model.rs"]
mod model;
#[path = "splice-recovery/oracle.rs"]
mod oracle;
#[path = "splice-recovery/process.rs"]
mod process;
#[path = "splice-recovery/publish.rs"]
mod publish;
#[path = "splice-recovery/record.rs"]
mod record;
#[path = "splice-recovery/recover.rs"]
mod recover;
#[path = "splice-recovery/runner.rs"]
mod runner;
#[path = "splice-recovery/serve.rs"]
mod serve;
#[path = "splice-recovery/store.rs"]
mod store;
#[path = "splice-recovery/takeover.rs"]
mod takeover;
#[path = "splice-recovery/verify.rs"]
mod verify;

use serde_json::{Value, json};
use std::error::Error;
use std::path::Path;

const PLAN: &[u8] = include_bytes!("../../../../docs/research/splice-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/splice-protocol.md");
const FROZEN_PLAN_SHA256: &str = "745bcecb91e9f8fcfedc3dc4ca1eb4f75aced3fc3c71c70d492638a2a25af0b6";

fn plan_checks(plan: &Value) -> Result<(), Box<dyn Error>> {
    let expect = |name: &str, want: Value| -> Result<(), Box<dyn Error>> {
        if plan[name] != want {
            return Err(format!("plan {name} is {}, the protocol says {want}", plan[name]).into());
        }
        Ok(())
    };
    expect("schema", json!("qoredb-splice/study/v1"))?;
    expect("bytes", json!(100000))?;
    expect("pages", json!([256, 1024, 4096, 16384]))?;
    expect(
        "shapes",
        json!(["Dot", "Shift", "Scatter", "Block", "Fresh"]),
    )?;
    expect("layouts", json!(["Log", "Tree", "Image"]))?;
    expect("cuts", json!(["Prepared", "One", "Both", "Reply"]))?;
    expect("siblings", json!([1, 8, 64]))?;
    expect("needle", json!("aba"))?;
    expect("positions", json!(8))?;
    expect("probe_ns", json!(32000))?;
    expect("limit_ns", json!(13896))?;
    expect("retained_pb", json!([2, 10]))?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [dir] => driver::study(Path::new(dir)),
        [mode, dir] if mode == "verify" => verify::run(Path::new(dir)),
        [mode, dir, layout, cut, shape] if mode == "publish" => {
            publish::child(Path::new(dir), layout, cut, shape)
        }
        [mode, dir, stage] if mode == "recover" => recover::child(Path::new(dir), stage),
        _ => Err(
            "usage: splice-recovery FRESH_DIR | verify DIRECTORY | publish DIR LAYOUT CUT SHAPE | recover DIR STAGE"
                .into(),
        ),
    }
}
