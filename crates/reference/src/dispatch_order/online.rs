use super::{Link, Result, checked, delivery, encode, sha, trial};
use qoredb::quorum::indexed::{Image, Serving};
use qoredb_goals::{convergence::online as plan, order::online as data};
use serde_json::{Value, json};
use std::path::Path;

pub(super) type Voters = [[data::Stamp; 3]; 2];

pub(super) fn compare(link: &Link, image: &Image) -> Result<Voters> {
    let audit = |id: usize| -> Result<[data::Stamp; 3]> {
        let voter = link.nodes[id].lock().map_err(|_| "online voter lock")?;
        let stamps = checked(voter.audit_online_index(image))?;
        serde_json::from_slice(&encode(&stamps)?).map_err(|e| e.to_string())
    };
    Ok([audit(0)?, audit(1)?])
}

pub(crate) fn run(root: &Path) -> Result<Value> {
    let (seed, binary_sha256) = delivery::setup(root)?;
    let mut samples = vec![];
    for (i, (path, case)) in data::schedule().into_iter().enumerate() {
        let mode = match path {
            data::Path::View => Serving::View,
            data::Path::Index => Serving::Index,
            data::Path::Fields => return Err("fields require a canonical transport".into()),
        };
        let row = trial(root, &seed, i, case, Some(delivery::Path::Push), Some(mode))?;
        samples.push(data::Sample {
            path,
            delivery: row.sample,
            voters: row.voters.ok_or("no selected records")?,
        });
    }
    let report = data::Report {
        schema: data::SCHEMA.into(),
        plan_sha256: sha(plan::PLAN),
        binary_sha256,
        qualification: "none".into(),
        domain: seed.config.domain.0,
        genesis_sha256: seed.sha256,
        samples,
    };
    let raw = encode(&report)?;
    if raw.len() > 4 << 20 {
        return Err("online report exceeds reservation".into());
    }
    crate::save(&root.join("report.json"), &raw)?;
    Ok(
        json!({"schema":report.schema,"sha256":sha(&raw),"binary_sha256":report.binary_sha256,
        "plan_sha256":report.plan_sha256,"samples":report.samples.len(),"qualification":"none"}),
    )
}
