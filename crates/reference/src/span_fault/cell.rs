//! One arm cell: private prefix, killed child, three survivor copies.
use super::{
    Context, Phase, Reference, Spec, arm_name, kill, net::Net, recover, spawn, stage, txs,
};
use crate::{Result, encode, joint, mkdir, ns, script::History, sha, write};
use qoredb::quorum::{Deposit, Leader, Preparation, Publication};
use qoredb_reference::{
    backup::{self, Seal},
    checked,
    local::Local,
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufReader, Write as _},
    path::Path,
    time::Instant,
};

fn charge(deposits: &[Deposit]) -> Vec<(u8, u64, [u64; 2], u64, u64)> {
    deposits
        .iter()
        .map(|d| (d.member, d.commands, d.owners, d.image, d.verified))
        .collect()
}

fn bytes_of(path: &Path) -> Result<u64> {
    let mut total = 0;
    for entry in fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            total += bytes_of(&entry.path())?;
        } else if kind.is_file() {
            total += entry.metadata().map_err(|e| e.to_string())?.len();
        } else {
            return Err("non-regular entry in a copied authority".into());
        }
    }
    Ok(total)
}

pub fn execute(
    root: &Path,
    seal: &Seal,
    reference: &Reference,
    arm: Preparation,
    phase: Phase,
    choice: u8,
) -> Result<Value> {
    let name = format!("{}-{}-{choice}", arm_name(arm), phase.name());
    let started = Instant::now();
    let dir = root.join(&name);
    mkdir(&dir)?;
    let child_dir = dir.join("child");
    mkdir(&child_dir)?;
    let authority = child_dir.join("authority");
    backup::restore(&root.join("seed"), seal, &authority)?;

    let build = Instant::now();
    let mut local = Local::open(&authority, seal.config, 2)?;
    let mut h = History::new(seal.config.domain);
    let mut exams = vec![];
    crate::run::before_loss(&mut local, &mut h, &mut exams)?;
    if sha(&encode(&h.log)?) != reference.digest {
        return Err("the prefix is not the shared deterministic prefix".into());
    }
    let head = local.head().clone();
    if head.slot != 8 || head != reference.head {
        return Err("the cell prefix is not the reference head".into());
    }
    drop(local);
    let prefix_ns = ns(build);
    let observed_text = super::private_text(&h.log)?;
    let spec = Spec {
        config: seal.config,
        term: 3,
        arm,
        phase,
        head: head.clone(),
        observed: observed_text.clone(),
    };
    write(&child_dir.join("spec.json"), &spec)?;

    let spawn_at = Instant::now();
    let mut process = spawn(&child_dir)?;
    let mut out = BufReader::new(process.stdout.take().ok_or("missing child stdout")?);
    let mut control = process.stdin.take();
    let observed = stage(&mut out, "observed")?;
    if observed["text"] != json!(observed_text)
        || observed["cut"] != json!(8)
        || observed["branch"] != json!(2)
    {
        return Err("the child observed another private result".into());
    }
    let observed_ns = ns(spawn_at);
    writeln!(control.as_mut().ok_or("missing child control")?, "{choice}")
        .map_err(|e| e.to_string())?;
    let prepared = stage(&mut out, "prepared")?;
    let prepare_ns = ns(spawn_at);
    let mut note = String::new();
    let mut boundary = Value::Null;
    let begin = Instant::now();
    if phase != Phase::Prepared {
        boundary = stage(&mut out, phase.name())?;
    }
    kill(&mut process, &mut note)?;
    let kill_ns = ns(begin);
    drop(control);

    let regen = dir.join("regenerated");
    mkdir(&regen)?;
    let regen_db = regen.join("authority");
    backup::restore(&root.join("seed"), seal, &regen_db)?;
    let regen_at = Instant::now();
    let mut local = Local::open(&regen_db, seal.config, 2)?;
    let mut rh = History::new(seal.config.domain);
    for slot in 1..=8 {
        rh.direct(local.service_mut(), slot)?;
    }
    if sha(&encode(&rh.log)?) != reference.digest {
        return Err("the regenerated prefix is not the shared prefix".into());
    }
    drop(local);
    let rnet = Net::open(
        &regen_db,
        seal.config,
        &[0, 1, 2],
        Publication::Suffix,
        None,
    )?;
    let regen_leader = checked(Leader::elect(seal.config, 3, rnet.clone()))?;
    if regen_leader.head() != &head {
        return Err("the regenerated prefix head differs".into());
    }
    let built = txs::build(&regen_leader, choice, false)?;
    let altered = txs::build(&regen_leader, choice, true)?;
    if built.base != altered.base {
        return Err("the altered cohort changed the authorized base".into());
    }
    let candidate = checked(regen_leader.prepare_ordered(arm, &built.txs))?;
    let identity = candidate.identity().to_string();
    let deposits = candidate.deposits().to_vec();
    drop(candidate);
    drop(regen_leader);
    rnet.close();
    let regen_ns = ns(regen_at);
    if prepared["identity"] != json!(identity)
        || prepared["commitment"] != json!(built.base.cut.commitment)
        || prepared["through"] != json!(8)
    {
        return Err("the regenerated cohort does not reproduce the prepared identity".into());
    }
    let recorded: Vec<Deposit> = serde_json::from_value(prepared["deposits"].clone())
        .map_err(|e| format!("child deposits: {e}"))?;
    if charge(&recorded) != charge(&deposits) {
        return Err("the deposits differ between the killed and regenerated copies".into());
    }

    let ctx = Context {
        config: seal.config,
        arm,
        phase,
        choice,
    };
    let mut copies = vec![];
    for removed in 0..3u8 {
        let copy_dir = dir.join(format!("copy-{removed}"));
        mkdir(&copy_dir)?;
        let copy_at = Instant::now();
        joint::copy(&authority, &copy_dir.join("authority"))?;
        let copy_ns = ns(copy_at);
        let copied_bytes = bytes_of(&copy_dir.join("authority"))?;
        let recovery = match recover::copy(&copy_dir, removed, &ctx, &built, &altered, &h) {
            Ok(value) => value,
            Err(error) => json!({"error":error,"checks":0}),
        };
        copies.push(
            json!({"removed":removed,"copy_ns":copy_ns,"copied_bytes":copied_bytes,
            "recovery":recovery}),
        );
    }
    let checks: u64 = copies
        .iter()
        .filter_map(|c| c["recovery"]["checks"].as_u64())
        .sum();
    let failed = copies.iter().any(|c| c["recovery"]["error"].is_string());
    Ok(json!({
        "arm":arm,"choice":choice,"phase":phase,"dir":name,"base":built.base,
        "prefix":{"head":head,"digest":reference.digest,"build_ns":prefix_ns,
            "exams":reference.exams},
        "observed":observed,
        "child":{"prepared":prepared,"boundary":boundary,"spawn_ns":observed_ns,
            "prepare_ns":prepare_ns,"kill_ns":kill_ns,"signal":9,"note":note},
        "regenerated":{"identity":identity,"prefix_ns":regen_ns,
            "content":built.content,"altered":altered.content,
            "altered_base":altered.base,"deposit_charge":charge(&deposits),
            "build_us":deposits.iter().map(|d|d.build_us).collect::<Vec<_>>(),
            "stage_us":deposits.iter().map(|d|d.stage_us).collect::<Vec<_>>()},
        "copies":copies,"checks":checks,"failed":failed,"elapsed_ns":ns(started),
    }))
}
