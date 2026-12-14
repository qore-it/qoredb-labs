use super::{Context, Phase, Spec, arm_name, net::Net, recover, txs};
use crate::{Result, encode, joint, mkdir, read, script::History, sha};
use qoredb::quorum::{Leader, Preparation, Publication};
use qoredb_reference::{
    backup::{self, Seal},
    checked,
    local::Local,
};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn stable(r: &Value) -> Value {
    json!({
        "slot":r["slot"],"content":r["content"],"historical":r["historical"],
        "feed":r["feed"],"retry":r["retries"],"fences":r["fences"],
        "unvoted":r["unvoted"],"redecided":r["redecided"]["identity"],
        "pending":r["open_pending"],"resume":r["resume"],"checks":r["checks"],
        "synced":r["members"]["sync"],"tail":r["members"]["tail"],
        "survivors":r["members"]["survivors"],"quorum":r["members"]["second"]["quorum"],
        "head":r["positions"]["reopened"]["members"][0]["head"],
    })
}

pub fn verify(root: &Path, pin: &str, scratch: &Path) -> Result<Value> {
    joint::outside(root, scratch)?;
    let path = root.join("report.json");
    let report: Value = read(&path)?;
    if sha(&fs::read(&path).map_err(|e| e.to_string())?) != pin {
        return Err("changed failure record".into());
    }
    let cells = report["cells"].as_array().ok_or("missing failure cells")?;
    if cells.len() != 12
        || report["schema"] != "qoredb-reference/span-fault/v1"
        || report["qualification_evidence"] != false
        || report["totals"]["ok"] != true
        || report["plan_sha256"] != sha(include_bytes!("../../../../docs/research/span-plan.json"))
        || report["protocol_sha256"]
            != sha(include_bytes!("../../../../docs/research/span-protocol.md"))
        || report["cells_digest"] != sha(&encode(cells)?)
    {
        return Err("unbound failure cells".into());
    }
    let seal: Seal = read(&root.join("seed.json"))?;
    if report["genesis"]["sha256"] != seal.sha256 || seal.head.slot != 0 {
        return Err("wrong failure genesis".into());
    }
    mkdir(scratch)?;
    let oracle = scratch.join("oracle");
    backup::restore(&root.join("seed"), &seal, &oracle)?;
    let mut db = Local::open(&oracle, seal.config, 2)?;
    let mut history = History::new(seal.config.domain);
    crate::run::before_loss(&mut db, &mut history, &mut vec![])?;
    let prefix = db.head().clone();
    if report["prefix"]["digest"] != sha(&encode(&history.log)?)
        || report["prefix"]["head"] != json!(prefix)
    {
        return Err("different failure prefix".into());
    }
    drop(db);
    let net = Net::open(&oracle, seal.config, &[0, 1, 2], Publication::Suffix, None)?;
    let leader = checked(Leader::elect(seal.config, 3, net))?;
    let mut verified = vec![];
    for (i, c) in cells.iter().enumerate() {
        let arm = [Preparation::Log, Preparation::Span][i / 6];
        let phase = [Phase::Prepared, Phase::Accepted, Phase::Applied][(i / 2) % 3];
        let choice = (i % 2) as u8;
        let ctx = Context {
            config: seal.config,
            arm,
            phase,
            choice,
        };
        let name = format!("{}-{}-{choice}", arm_name(arm), phase.name());
        let dir = root.join(&name).join("child");
        let spec: Spec = read(&dir.join("spec.json"))?;
        let built = txs::build(&leader, choice, false)?;
        let altered = txs::build(&leader, choice, true)?;
        let prepared = checked(leader.prepare_ordered(arm, &built.txs))?;
        if spec.config != seal.config
            || spec.head != prefix
            || spec.phase != phase
            || spec.arm != arm
            || spec.term != 3
            || spec.observed != super::private_text(&history.log)?
            || c["dir"] != name
            || c["base"] != json!(built.base)
            || c["child"]["signal"] != 9
            || c["child"]["prepared"]["identity"] != prepared.identity()
            || c["regenerated"]["identity"] != prepared.identity()
            || c["observed"]["text"] != spec.observed
            || c["failed"] != false
        {
            return Err("incorrect client or preparation evidence".into());
        }
        for removed in 0..3 {
            let staging = scratch.join(format!("trial-{i}-{removed}"));
            mkdir(&staging)?;
            joint::copy(&dir.join("authority"), &staging.join("authority"))?;
            let replay = recover::copy(&staging, removed, &ctx, &built, &altered, &history)?;
            if stable(&replay) != stable(&c["copies"][removed as usize]["recovery"]) {
                return Err(format!("different survivor outcome: {name}/{removed}"));
            }
            verified.push(stable(&replay));
            fs::remove_dir_all(staging).map_err(|e| e.to_string())?;
        }
    }
    Ok(
        json!({"ok":true,"record":pin,"verified":verified.len(),"stable_sha256":sha(&encode(&verified)?),
        "qualification_evidence":false}),
    )
}
