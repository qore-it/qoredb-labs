//! Generated, non-promoting evaluation of the local integrated reference.
#![forbid(unsafe_code)]
mod capacity;
mod dispatch_order;
mod evidence;
mod fault;
mod file_order;
mod joint;
mod late_order;
mod mixed;
#[cfg(feature = "mount-trial")]
mod mount_order;
mod native_order;
#[path = "../../engine/tests/branches/oracle.rs"]
mod oracle;
mod owner_order;
mod policy;
mod queries;
mod resources;
mod routes;
mod run;
mod script;
#[cfg(feature = "mount-trial")]
mod sector_order;
mod span_fault;
#[cfg(feature = "mount-trial")]
mod value_order;
mod wave_order;

use qoredb_goals::canonical::sha256_hex as sha;
use qoredb_goals::order::Study;
use qoredb_reference::Result;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, File},
    io::Write,
    path::Path,
    process::ExitCode,
    time::Instant,
};

const PLAN: &[u8] = include_bytes!("../../../docs/research/domain-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/domain-protocol.md");

fn ns(since: Instant) -> u64 {
    since.elapsed().as_nanos().try_into().unwrap_or(u64::MAX)
}

fn save(p: &Path, raw: &[u8]) -> Result<()> {
    File::create_new(p)
        .and_then(|mut f| f.write_all(raw).and_then(|_| f.sync_all()))
        .map_err(|e| format!("{}: {e}", p.display()))
}

fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|e| e.to_string())
}
fn write<T: Serialize>(p: &Path, value: &T) -> Result<()> {
    save(p, &encode(value)?)
}
fn read<T: DeserializeOwned>(p: &Path) -> Result<T> {
    if fs::metadata(p).map_err(|e| e.to_string())?.len() > 16 * 1024 * 1024 {
        return Err("oversized evidence".into());
    }
    serde_json::from_slice(&fs::read(p).map_err(|e| e.to_string())?)
        .map_err(|e| format!("{}: {e}", p.display()))
}
fn mkdir(p: &Path) -> Result<()> {
    fs::create_dir(p).map_err(|e| format!("{}: {e}", p.display()))
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    match execute(&args) {
        Ok(v) => {
            println!("{v}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn execute(args: &[String]) -> Result<Value> {
    match args {
        #[cfg(feature="mount-trial")]
        [cmd, dir, pin, out] if cmd=="readback-order"=>sector_order::volume::readback::run(Path::new(dir),pin,Path::new(out)),
        #[cfg(feature="mount-trial")]
        [cmd, dir, pin, out] if cmd=="admit-order"=>sector_order::volume::admit::run(Path::new(dir),pin,Path::new(out)),
        #[cfg(feature="mount-trial")]
        [cmd, dir, pin, out] if cmd=="retire-order"=>sector_order::volume::retire::run(Path::new(dir),pin,Path::new(out)),
        #[cfg(feature="mount-trial")]
        [cmd, dir, pin, out] if cmd=="pair-order"=>sector_order::volume::pair::run(Path::new(dir),pin,Path::new(out)),
        #[cfg(feature="mount-trial")]
        [cmd, dir, pin, out] if cmd=="overlap-order"=>sector_order::volume::overlap::run(Path::new(dir),pin,Path::new(out)),
        #[cfg(feature="mount-trial")]
        [cmd, dir, pin, out] if cmd=="custody-order"=>sector_order::volume::custody::run(Path::new(dir),pin,Path::new(out)),
        #[cfg(feature="mount-trial")]
        [cmd, dir, pin, out] if cmd=="fence-order"=>sector_order::volume::fence::run(Path::new(dir),pin,Path::new(out)),
        #[cfg(feature="mount-trial")]
        [cmd, dir, pin, out] if cmd=="column-order"=>sector_order::volume::columns::run(Path::new(dir),pin,Path::new(out)),
        #[cfg(feature="mount-trial")]
        [cmd, dir, pin, out] if cmd=="directory-order"=>sector_order::volume::run(Path::new(dir),pin,Path::new(out)),
        #[cfg(feature="mount-trial")]
        [cmd, dir, pin, values, out] if cmd=="fold-routes"=>sector_order::projection::run(Path::new(dir),pin,Path::new(values),Path::new(out)),
        #[cfg(feature="mount-trial")]
        [cmd, dir, pin, out] if cmd=="sector-order"=>sector_order::run(Path::new(dir),pin,Path::new(out)),
        #[cfg(feature="mount-trial")]
        [cmd, dir, pin, out] if cmd=="scan-values"=>value_order::scan::run(Path::new(dir),pin,Path::new(out)),
        #[cfg(feature="mount-trial")]
        [cmd, prior, pin, dir] if cmd=="value-order"=>value_order::run(Path::new(prior),pin,Path::new(dir)),
        #[cfg(feature="mount-trial")]
        [cmd, file, pin, wave, dir] if cmd=="mount-order"=>mount_order::run(Path::new(file),pin,Path::new(wave),Path::new(dir)),
        [cmd, input, pin, dir] if cmd == "file-order" => file_order::run(Path::new(input),pin,Path::new(dir)),
        [cmd, input, pin, dir] if cmd == "native-order" => native_order::run(Path::new(input),pin,Path::new(dir)),
        [cmd, flag, dir] if cmd == "late-order" && flag == "--generated" => late_order::run(Path::new(dir), Study::Late),
        [cmd, flag, dir] if cmd == "vote-order" && flag == "--generated" => late_order::run(Path::new(dir), Study::Vote),
        [cmd, flag, dir] if cmd == "incremental-order" && flag == "--generated" => late_order::run(Path::new(dir), Study::Incremental),
        [cmd, flag, dir] if cmd == "cut-order" && flag == "--generated" => late_order::run(Path::new(dir), Study::Cut),
        [cmd, flag, dir] if cmd == "wave-order" && flag == "--generated" => wave_order::run(Path::new(dir)),
        [cmd, flag, dir] if cmd == "dispatch-order" && flag == "--generated" => dispatch_order::run(Path::new(dir)),
        [cmd, flag, dir] if cmd == "delivery-order" && flag == "--generated" => dispatch_order::delivery::run(Path::new(dir)),
        [cmd, flag, dir] if cmd == "online-order" && flag == "--generated" => dispatch_order::online::run(Path::new(dir)),
        [cmd, flag, dir] if cmd == "layout-order" && flag == "--generated" => dispatch_order::layout::run(Path::new(dir)),
        [cmd, flag, dir] if cmd == "lifecycle-order" && flag == "--generated" => dispatch_order::lifecycle::run(Path::new(dir)),
        [cmd, flag, dir] if cmd == "address-order" && flag == "--generated" => dispatch_order::address::run(Path::new(dir)),
        [cmd, flag, dir] if cmd == "causal-order" && flag == "--generated" => dispatch_order::causal::run(Path::new(dir)),
        [cmd, source, pin, dir] if cmd=="owner-order" => owner_order::run(Path::new(source),pin,Path::new(dir)),
        [s, dir, digest, scratch] if s == "span-fault-verify" => {
            span_fault::verify(Path::new(dir),digest,Path::new(scratch))
        }
        [cmd, flag, dir] if cmd == "span" && flag == "--generated" => capacity::study(Path::new(dir)),
        [cmd, flag, dir] if cmd == "span-fault" && flag == "--generated" => span_fault::run(Path::new(dir)),
        [s, dir] if s == "--span-interrupt" => span_fault::child(Path::new(dir)),
        [cmd, flag, dir] if cmd == "capacity" && flag == "--generated" => {
            capacity::run(Path::new(dir), None)
        }
        [cmd, flag, dir, us, groups, warm] if cmd == "capacity" && flag == "--generated" => {
            let n = |s: &str| s.parse().map_err(|_| "expected unsigned capacity parameter");
            capacity::run(Path::new(dir), Some([n(us)?, n(groups)?, n(warm)?]))
        }
        [cmd, dir, pin, scratch] if cmd == "capacity-verify" => {
            capacity::verify(Path::new(dir), pin, Path::new(scratch))
        }
        [cmd, dir, pin, scratch] if cmd == "capacity-cross" => {
            capacity::compare(Path::new(dir), pin, Path::new(scratch))
        }
        [s] if s == "plan" => Ok(
            json!({"profile":serde_json::from_slice::<Value>(PLAN).map_err(|e|e.to_string())?,
            "plan_sha256":sha(PLAN),"protocol_sha256":sha(PROTOCOL)}),
        ),
        [s, dir] if s == "--interrupt" => fault::child(Path::new(dir)),
        [cmd, flag, dir] if cmd == "run" && flag == "--generated" => run::all(Path::new(dir)),
        [cmd, dir, anchor, scratch] if cmd == "verify" => {
            evidence::verify(Path::new(dir), anchor, Path::new(scratch))
        }
        _ => Err(concat!(
            "usage: qoredb-reference plan | run|span|span-fault|late-order|vote-order|incremental-order|cut-order|wave-order|dispatch-order|delivery-order|online-order|layout-order|lifecycle-order|causal-order|address-order --generated FRESH",
            " | file-order WAVE_DIR WAVE_SHA256 FRESH | mount-order FILE_DIR FILE_SHA256 WAVE_DIR FRESH (mount-trial)",
            " | native-order LIFECYCLE_DIR LIFECYCLE_SHA256 FRESH",
            " | owner-order DISPATCH_DIR DISPATCH_SHA256 FRESH",
            " | value-order MOUNT_DIR MOUNT_SHA256 FRESH (mount-trial) | scan-values|sector-order VALUE_DIR VALUE_SHA256 FRESH (mount-trial)",
            " | fold-routes SECTOR_DIR SECTOR_SHA256 VALUE_DIR FRESH (mount-trial) | directory-order ROUTE_DIR ROUTE_SHA256 FRESH (mount-trial)",
            " | column-order DIRECTORY_DIR DIRECTORY_SHA256 FRESH (mount-trial) | fence-order COLUMN_DIR COLUMN_SHA256 FRESH (mount-trial)",
            " | custody-order FENCE_DIR FENCE_SHA256 FRESH (mount-trial)",
            " | overlap-order CUSTODY_DIR CUSTODY_SHA256 FRESH (mount-trial)",
            " | pair-order OVERLAP_DIR OVERLAP_SHA256 FRESH (mount-trial)",
            " | retire-order PAIR_DIR PAIR_SHA256 FRESH (mount-trial)",
            " | admit-order RETIRE_DIR RETIRE_SHA256 FRESH (mount-trial)",
            " | readback-order ADMIT_DIR ADMIT_SHA256 FRESH (mount-trial)",
            " | capacity --generated FRESH [PERIOD_US GROUPS WARM_GROUPS] | verify|capacity-verify|capacity-cross|span-fault-verify RUN SHA256 FRESH"
        ).into()),
    }
}
