use super::handoff::{Case, Disk, Snap, durable, observe, snap_json};
use serde_json::Value;

fn parse_snap(v: &Value) -> Option<Snap> {
    let c = &v["case"];
    let case = Case {
        old: c["old"].as_u64()?.try_into().ok()?,
        new: c["new"].as_u64()?.try_into().ok()?,
        first: c["first"].as_u64()?.try_into().ok()?,
        parent: c["parent"].as_u64()?.try_into().ok()?,
        candidate: c["candidate"].as_u64()?.try_into().ok()?,
        rival: c["rival"].as_bool()?,
    };
    let mut disk = [Disk::default(); 3];
    let raw = v["disk"].as_array()?;
    if raw.len() != 3 {
        return None;
    }
    for (i, item) in raw.iter().enumerate() {
        disk[i] = Disk {
            parent: item["parent"].as_u64()?.try_into().ok()?,
            term: item["term"].as_u64()?.try_into().ok()?,
            value: item["value"].as_u64()?.try_into().ok()?,
            closed: item["closed"].as_bool()?,
        };
    }
    let debt = v["debt"].as_array()?;
    if debt.len() != 3 {
        return None;
    }
    Some(Snap {
        case,
        cut: v["cut"].as_u64()?.try_into().ok()?,
        survivors: v["survivors"].as_u64()?.try_into().ok()?,
        disk,
        recovery: v["recovery"].as_u64()?.try_into().ok()?,
        debt: [
            debt[0].as_u64()?.try_into().ok()?,
            debt[1].as_u64()?.try_into().ok()?,
            debt[2].as_u64()?.try_into().ok()?,
        ],
    })
}

pub(super) fn validate_witness(snap: &Value, install: usize) -> Result<Snap, String> {
    let parsed = parse_snap(snap).ok_or("malformed handoff snapshot witness")?;
    let disk = durable(parsed.case, install, parsed.cut)?;
    let expected = observe(parsed.case, parsed.cut, parsed.survivors, disk)?;
    if snap_json(&expected) != *snap {
        return Err("handoff snapshot witness disagrees with durable prefix".into());
    }
    Ok(parsed)
}
