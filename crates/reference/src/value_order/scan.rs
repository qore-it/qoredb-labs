use super::*;
use qoredb::{StoreId, quorum::indexed::generation::Selection};
use value::{Pass, SCAN_SCHEMA, Scans};

pub(crate) fn run(prior: &Path, pin: &str, root: &Path) -> Result<Value> {
    let bytes = pinned(&prior.join("report.json"), pin, 4 << 20)?;
    let report: Report = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if report.schema != value::SCHEMA
        || report.qualification != "none"
        || report.profile != order::PROFILE
    {
        return Err("wrong value trial".into());
    }
    mkdir(root)?;
    let mut passes = vec![];
    for h in report.histories {
        let base = prior.join(format!("{:?}", h.shape));
        let width = if h.shape == Shape::Abandon { 8 } else { 24 };
        for a in h.layouts {
            let dir = base.join(format!("{:?}-{}-{}", a.layout, a.cohorts, a.k));
            if !value::WIDTHS.contains(&a.cohorts) || a.cases.len() != value::COHORTS / a.cohorts {
                return Err("invalid coverage".into());
            }
            let positions = a.cohorts * width;
            for (i, c) in a.cases.iter().enumerate() {
                let selection = Selection {
                    domain: StoreId(h.source.domain),
                    epoch: value::EPOCH,
                    root_sha256: &c.root_sha256,
                    first: positions * i,
                    positions,
                };
                let path = dir.join(i.to_string());
                for omitted in [0, 3] {
                    let start = Instant::now();
                    let pass = checked(selection.scan(&path, omitted))?;
                    let elapsed_ns = ns(start);
                    let values_sha256 = sha(&encode(&json!(pass.documents))?);
                    if c.sweeps
                        .get(1)
                        .is_none_or(|s| s.values_sha256 != values_sha256)
                    {
                        return Err("wrong scanned versions".into());
                    }
                    passes.push(Pass {
                        root_sha256: c.root_sha256.clone(),
                        omitted,
                        elapsed_ns,
                        pages: pass.checked_pages,
                        missing_pages: pass.missing_pages,
                        root_bytes: pass.root_bytes,
                        values_sha256,
                    });
                }
            }
        }
    }
    let result = Scans {
        schema: SCAN_SCHEMA.into(),
        source_sha256: pin.into(),
        qualification: "none".into(),
        binary_sha256: sha(&io(std::env::current_exe().and_then(fs::read))?),
        passes,
    };
    let raw = encode(&result)?;
    save(&root.join("report.json"), &raw)?;
    sync(root)?;
    Ok(
        json!({"schema":SCAN_SCHEMA,"sha256":sha(&raw),"passes":result.passes.len(),"qualification":"none"}),
    )
}
