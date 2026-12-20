use super::*;
use qoredb_goals::{convergence::address::PLAN, order::address as data};
use std::{io::Read, os::unix::fs::MetadataExt};

fn inventory(root: &Path, histories: usize) -> Result<String> {
    let mut rows = Vec::with_capacity(histories * 16);
    for i in 0..histories {
        let dir = root.join(format!("history-{i:03}"));
        for (id, member) in ["0", "1", "2", "learner"].into_iter().enumerate() {
            for name in ["ledger", "view", "data/a", "data/b"] {
                let path = dir.join(member).join(name).join("store.qdb");
                let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
                if !meta.is_file() || meta.nlink() != 1 || !(1..=16 << 20).contains(&meta.len()) {
                    return Err("invalid closed address store".into());
                }
                let mut raw = Vec::with_capacity(meta.len() as usize);
                fs::File::open(path)
                    .and_then(|f| f.take((16 << 20) + 1).read_to_end(&mut raw))
                    .map_err(|e| e.to_string())?;
                if raw.len() as u64 != meta.len() {
                    return Err("changed closed address store".into());
                }
                rows.push((i, id, name, meta.len(), sha(&raw)));
            }
        }
    }
    Ok(sha(&encode(&rows)?))
}

pub(super) fn capture(link: &Link, history: &History, extra: &mut data::Extra) -> Result<()> {
    extra.reads = link.read_times(history.result.start_ns, history.result.drained_ns)?;
    if extra.arm == data::Arm::Fields {
        let table = |i: usize| -> Result<data::Table> {
            let voter = link.nodes[i].lock().map_err(|_| "field audit lock")?;
            let fields = checked(voter.audit_fields())?;
            serde_json::from_slice(&encode(&fields)?).map_err(|e| e.to_string())
        };
        extra.tables = Some([table(0)?, table(1)?]);
    }
    Ok(())
}

pub(crate) fn run(root: &Path) -> Result<Value> {
    let (seed, binary_sha256) = delivery::setup(root)?;
    let mut samples = vec![];
    for (i, (arm, case)) in data::schedule().into_iter().enumerate() {
        let mut observer = lifecycle::Observer::new(data::OBSERVER, None);
        observer.address = Some(data::Extra {
            arm,
            reads: vec![],
            tables: None,
        });
        let base = layout::run_case(root, &seed, i, case, Some(&mut observer))?;
        let extra = observer.address.take().ok_or("lost read evidence")?;
        let sample = data::Sample {
            history: observer.finish(base)?,
            extra,
        };
        let raw = encode(&sample)?;
        if raw.len() > 256 << 10 {
            return Err("oversized address sample".into());
        }
        save(&root.join(format!("sample-{i:03}.json")), &raw)?;
        samples.push(sha(&raw));
    }
    let manifest = data::Report {
        schema: data::SCHEMA.into(),
        plan_sha256: sha(PLAN),
        binary_sha256,
        qualification: "none".into(),
        domain: seed.config.domain.0,
        genesis_sha256: seed.sha256,
        samples,
    };
    let raw = encode(&manifest)?;
    let inventory_sha256 = inventory(root, manifest.samples.len())?;
    save(&root.join("report.json"), &raw)?;
    Ok(
        json!({"schema":manifest.schema,"sha256":sha(&raw),"binary_sha256":manifest.binary_sha256,
        "plan_sha256":manifest.plan_sha256,"inventory_sha256":inventory_sha256,
        "samples":manifest.samples.len(),"qualification":"none"}),
    )
}

#[test]
fn inventory_commits_to_unused_bytes_and_store_positions() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("history-000");
    let mut hashes = vec![];
    for (i, member) in ["0", "1", "2", "learner"].iter().enumerate() {
        for name in ["ledger", "view", "data/a", "data/b"] {
            let store = dir.join(member).join(name);
            fs::create_dir_all(&store).unwrap();
            let body = vec![0; 140001];
            fs::write(store.join("store.qdb"), &body).unwrap();
            hashes.push(json!([0, i, name, body.len(), sha(&body)]));
        }
    }
    let pin = inventory(tmp.path(), 1).unwrap();
    assert_eq!(pin, sha(&encode(&hashes).unwrap()));
    let mut altered = vec![0; 140001];
    altered[140000] = 1;
    let store = dir.join("0/ledger/store.qdb");
    fs::write(&store, altered).unwrap();
    assert_ne!(inventory(tmp.path(), 1).unwrap(), pin);
    fs::remove_file(store).unwrap();
    assert!(inventory(tmp.path(), 1).is_err());
}
