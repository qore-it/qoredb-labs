use crate::{Result, read, script::History};
use qoredb::{RuleCompression, handoff::branches::Select};
use qoredb_reference::{
    backup::Seal,
    catalog::{Catalog, Selection},
    local::Service,
    view,
};
use serde_json::{Value, json};
use std::{fs, path::Path};

pub fn outside(root: &Path, scratch: &Path) -> Result<()> {
    let parent = scratch
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let src = root.canonicalize().map_err(|e| e.to_string())?;
    let out = parent.canonicalize().map_err(|e| e.to_string())?;
    if out.starts_with(src) || scratch.try_exists().map_err(|e| e.to_string())? {
        return Err("verification needs a fresh directory outside the evidence".into());
    }
    Ok(())
}

pub(crate) fn copy(src: &Path, dst: &Path) -> Result<()> {
    if !fs::symlink_metadata(src)
        .map_err(|e| e.to_string())?
        .is_dir()
    {
        return Err("not a physical directory".into());
    }
    crate::mkdir(dst)?;
    for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
        let e = entry.map_err(|e| e.to_string())?;
        let kind = e.file_type().map_err(|e| e.to_string())?;
        let p = dst.join(e.file_name());
        if kind.is_file() {
            fs::copy(e.path(), p).map_err(|e| e.to_string())?;
        } else if kind.is_dir() {
            copy(&e.path(), &p)?;
        } else {
            return Err("non-regular projection entry".into());
        }
    }
    Ok(())
}

pub fn challenge(
    dir: &Path,
    scratch: &Path,
    name: &str,
    l: &Service,
    h: &History,
    r: &Value,
) -> Result<Value> {
    if name == "Native" {
        return Ok(Value::Null);
    }
    let dst = scratch.join(format!("{name}-projection"));
    copy(&dir.join("projections"), &dst)?;
    let mut restored = vec![];
    for b in 0..3 {
        let root = dst.join(b.to_string());
        let pin: Selection = serde_json::from_value(r["projection"][b]["selected"].clone())
            .map_err(|e| e.to_string())?;
        let original = Catalog::open(&root, l, &pin)?;
        let actor = crate::script::actor(b as u32);
        let v = view(l, actor, b as u32, Some(8))?;
        let check = |store: &Catalog| -> Result<()> {
            for cut in [&v, &pin.view] {
                for (key, sel) in [
                    (0, Select::Effective(20)),
                    (9, Select::Latest),
                    (31, Select::Latest),
                    (222, Select::Latest),
                ] {
                    if store.point(l, actor, cut, key, sel)?.document
                        != h.oracle.point(cut, key, sel)
                    {
                        return Err("regeneration changed a historical answer".into());
                    }
                }
                let q = crate::queries::query(Select::Latest, Some("red"));
                let p = store.page(l, actor, cut, &q, None, 64)?;
                if p.next.is_some() || p.hits != h.oracle.page(cut, &q) {
                    return Err("repaired ranking changed".into());
                }
            }
            Ok(())
        };
        check(&original)?;
        drop(original);
        let unit = root.join(format!("g{}/projection/unit-even", pin.generation));
        fs::rename(&unit, root.join("missing-unit")).map_err(|e| e.to_string())?;
        if Catalog::open(&root, l, &pin).is_ok() {
            return Err("missing unit was still readable".into());
        }
        let mut foreign = pin.clone();
        foreign.actor = 999;
        if Catalog::recover(&root, l, &foreign, &RuleCompression).is_ok() {
            return Err("foreign rebuild authorized".into());
        }
        let new = Catalog::recover(&root, l, &pin, &RuleCompression)?;
        check(&new)?;
        if new.selection().generation <= pin.generation || Catalog::open(&root, l, &pin).is_ok() {
            return Err("old selection survived replacement".into());
        }
        restored.push(json!({"branch":b,"from":pin.generation,"to":new.selection().generation,
            "cuts":[8,pin.view.cut.through],"missing_refused":true,"old_refused":true,"forged_refused":true}));
    }
    Ok(json!(restored))
}

fn count(v: &Value) -> Result<u64> {
    v.as_u64().ok_or("invalid integer in joint screen".into())
}

pub fn screen(dir: &Path, seal: &Seal, arm: &Value, bundle: &Value, digest: &str) -> Result<Value> {
    let name = arm["arm"].as_str().ok_or("missing arm")?;
    let work: Value = read(&dir.join("mixed.json"))?;
    let card = bundle["arms"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["arm"] == name))
        .ok_or("missing deployment")?;
    let voter_bytes: u64 = seal
        .members
        .iter()
        .flat_map(|m| &m.stores)
        .map(|s| s.frames)
        .sum();
    let observations: Vec<crate::queries::Exam> = read(&dir.join("exams.json"))?;
    let ledger = &arm["inventory"];
    let row = |goal: &str, observed: Value, lacks: &str| json!({"goal":goal,"observed":observed,"open":lacks,"qualified":false});
    let visits = arm["published_reads"]
        .as_array()
        .ok_or("missing client queries")?;
    let mixed: Vec<_> = visits
        .iter()
        .filter(|v| matches!(v["through"].as_u64(), Some(28..=72)))
        .collect();
    if mixed.len() != 12 {
        return Err("wrong concurrent query count".into());
    }
    let total = |field: &str| mixed.iter().map(|r| count(&r[field])).sum::<Result<u64>>();
    let decisions = arm["policy"].clone();
    let rows = vec![
        row(
            "G01",
            json!({"moves":card["moves"],"packs":card["packs"],"generation":seal.config.generation,
            "stages":arm["transitions"],"audit_peak":card["mixed"]["audit_peak"]}),
            "indefinite bounded maintenance, reclamation and autonomous placement at scale",
        ),
        row(
            "G02",
            card["mixed"].clone(),
            "sustained representative input, approved SLOs and saturation envelope",
        ),
        row(
            "G03",
            json!({"positions":ledger["positions"],"conflicts":2,"unique_conflicts":2,"read_only":2,
            "retried_after_promotion":arm["promoted_retries"],"retry_after_restore":arm["restored"]["certified"]}),
            "general strict-serializable histories, durable cross-site decisions and interactive load",
        ),
        row(
            "G04",
            json!({"paths":arm["restored"]["regenerated"]["deliveries"],"delete_facts":ledger["deletes"]}),
            "arbitrary ancestry, merge, physical erasure and cross-organization isolation",
        ),
        row(
            "G05",
            json!({"restored_points":observations.iter().map(|v|v.points).sum::<usize>(),
            "replayed_points":arm["restored"]["regenerated"]["points"]}),
            "large cold origins and approved failure profile",
        ),
        row(
            "G06",
            json!({"range_and_search_pages":observations.iter().map(|v|v.pages).sum::<u64>()}),
            "bounded internal work for general ranges, skew and corrections",
        ),
        row(
            "G07",
            json!({"selected_cuts":observations.len(),"ranked_queries":observations.len()*5}),
            "representative corpus, degraded search cost and bounded reranking",
        ),
        row(
            "G08",
            arm["subscriber"].clone(),
            "multiple long-lived subscribers, backpressure and independent durable consumer checkpoints",
        ),
        row(
            "G09",
            json!({"policy":decisions,"read_ns":total("read_ns")?,"refresh_ns":total("refresh_ns")?,
            "resource_observations":arm["resources"],"copy_bytes":work["repair_bytes"]}),
            "energy, full fleet cost, repeated workload transfer and a qualifying learned advantage",
        ),
    ];
    Ok(
        json!({"screen":"reduced-synthetic","claim":"none","ok":work["screen"],
        "arm":name,"source":digest,"history":bundle["history"],"scope":"one generated local history, no representative holdout",
        "logical_vs_physical":{"logical_payload_bytes":ledger["retained_bytes"],
            "stored_frame_bytes":voter_bytes+count(&card["projection_bytes"])?,
            "voter_frames":voter_bytes,"extra_projection_frames":card["projection_bytes"]},
        "gate":qoredb_goals::qoredb_gate().id(),"goals":rows}),
    )
}
