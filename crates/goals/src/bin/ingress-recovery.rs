//! Ingress 021: physical Joined/Local/Resident recovery through two takeovers.

#[path = "ingress-recovery/controls.rs"]
mod controls;
#[path = "ingress-recovery/driver.rs"]
mod driver;
#[path = "ingress-recovery/evidence.rs"]
mod evidence;
#[path = "ingress-recovery/model.rs"]
mod model;
#[path = "ingress-recovery/oracle.rs"]
mod oracle;
#[path = "ingress-recovery/owner.rs"]
mod owner;
#[path = "ingress-recovery/publish.rs"]
mod publish;
#[path = "ingress-recovery/recover.rs"]
mod recover;
#[path = "ingress-recovery/retry.rs"]
mod retry;
#[path = "ingress-recovery/runner.rs"]
mod runner;
#[path = "ingress-recovery/store.rs"]
mod store;
#[path = "ingress-recovery/verify.rs"]
mod verify;

use serde_json::{Value, json};
use std::error::Error;
use std::path::Path;

const PLAN: &[u8] = include_bytes!("../../../../docs/research/ingress-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/ingress-protocol.md");
const FROZEN_PLAN_SHA256: &str = "666964a7bbf268fde6b016e266f910a2766c4d3571483c26651d6d6bd1901fe2";

fn plan_checks(plan: &Value) -> Result<(), Box<dyn Error>> {
    let expect = |name: &str, want: Value| -> Result<(), Box<dyn Error>> {
        if plan[name] != want {
            return Err(format!("plan {name} is {}, the protocol says {want}", plan[name]).into());
        }
        Ok(())
    };
    expect("schema", json!("qoredb-ingress/study/v1"))?;
    expect("owners", json!(2))?;
    expect("needle", json!("aba"))?;
    expect("recovery_arms", json!(["Joined", "Local", "Resident"]))?;
    expect("cuts", json!(["Assembly", "Ready", "One", "Both", "Reply"]))?;
    expect("positions", json!(8))?;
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
        [mode, dir, index] if mode == "owner" => owner::child(Path::new(dir), index),
        [mode, dir, stage] if mode == "recover" => recover::child(Path::new(dir), stage),
        _ => Err("usage: ingress-recovery FRESH_DIR | verify DIRECTORY | publish DIR LAYOUT CUT SHAPE | owner DIR INDEX | recover DIR STAGE".into()),
    }
}
