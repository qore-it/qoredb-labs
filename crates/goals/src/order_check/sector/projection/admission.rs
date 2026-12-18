//! Intersect alternative workloads at one placement, not favorable rows at different sites.
use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
struct Common {
    shapes: BTreeSet<String>,
    max_pool: u64,
    max_resident: u64,
    minimum: u64,
    missed: usize,
    device_misses: usize,
    probe_misses: usize,
}

pub(super) fn common(rows: &[Value]) -> Result<Vec<Value>> {
    let mut groups = BTreeMap::<(u64, u64, u64, u64), Common>::new();
    for r in rows {
        let shape = r["shape"].as_str().ok_or_else(|| bad("missing shape"))?;
        for width in [512, 4096] {
            let key = (number(r, "pb")?, number(r, "k")?, number(r, "n")?, width);
            let g = groups.entry(key).or_default();
            require(g.shapes.insert(shape.to_owned()), "duplicated placement")?;
            g.max_resident = g.max_resident.max(number(r, "resident_bytes")?);
            let mut modes = BTreeSet::new();
            for m in r["passes"]
                .as_array()
                .ok_or_else(|| bad("missing price"))?
                .iter()
                .filter(|m| m["width"] == width)
            {
                require(
                    modes.insert(m["mode"].to_string()),
                    "duplicated access mode",
                )?;
                g.max_pool = g.max_pool.max(number(&m["current"], "pool")?);
                if let Some(bound) = m["minimum_folded_ppm"].as_u64() {
                    g.minimum = g.minimum.max(bound);
                } else {
                    g.missed += 1;
                }
                g.device_misses += usize::from(m["joint_device"] != true);
                g.probe_misses += usize::from(m["joint_probe"] != true);
            }
            require(modes.len() == data::MODES.len(), "incomplete access matrix")?;
        }
    }
    groups.into_iter().map(|((pb,k,n,width),g)|{
        require(g.shapes.len()==SHAPES.len(),"incomplete placement")?;
        Ok(json!({"pb":pb,"k":k,"n":n,"width":width,"max_pool":g.max_pool,"max_resident":g.max_resident,
            "minimum_folded_ppm":(g.missed==0).then_some(g.minimum),"missed":g.missed,
            "joint_device":g.device_misses==0,"joint_probe":g.probe_misses==0}))
    }).collect()
}

fn slack(budget: u64, steps: &[u64], gbps: u64) -> Value {
    let serialize = steps
        .iter()
        .map(|bytes| (bytes * 8).div_ceil(gbps))
        .sum::<u64>();
    let busy = serialize + steps.len() as u64 * 32_000;
    json!({"gbps":gbps,"serialization_ns":serialize,
        "remaining_ns":budget.checked_sub(serialize),"remaining_with_32us_per_step_ns":budget.checked_sub(busy)})
}

fn path_price(name: &str, stages: &[u64], budget: u64) -> Value {
    let bytes = stages.iter().sum::<u64>();
    let rates = [1, 10, 25, 100].map(|gbps| slack(budget, stages, gbps));
    json!({"name":name,"bytes_per_member":bytes,"durable_steps":stages,
        "minimum_bps_per_member":(bytes*1_000_000_000).div_ceil(budget),"wire":rates})
}

pub(super) fn ordering(cli: &Cli, mount: &Value) -> Result<Value> {
    let pin = mount["file_sha256"]
        .as_str()
        .ok_or_else(|| bad("missing file pin"))?;
    let path = Path::new(required(cli, "file")?).join("report.json");
    let control: order::file::Report = serde_json::from_slice(&pinned(&path, pin, 4 << 20)?)?;
    let measured = number(mount, "device_ns")?;
    let mut windows = vec![];
    for shape in SHAPES {
        let image = file::oracle::image(control.domain, shape)?;
        let mut charged = 0;
        for (i, record) in image.records.iter().enumerate() {
            let useful = file::prices::window_bytes(shape, i)?;
            let budget = useful * 8;
            charged += useful;
            let full = record.len() as u64;
            require(full > 4096 && useful > 0, "invalid outcome geometry")?;
            windows.push(json!({"shape":shape,"window":i,"useful":useful,"budget_ns":budget,
                "local_best_fits":measured<=budget,
                "paths":[path_price("indexed",&[full],budget),path_price("split",&[full-4096,4096],budget),
                    path_price("staged_mark",&[full,64],budget)],
                "mark_only_if_already_durable":path_price("mark_only",&[64],budget)}));
        }
        require(charged == image.useful, "outcome charge lost a decision")?;
    }
    Ok(
        json!({"file_sha256":pin,"measured_optimistic_ns":measured,"windows":windows,
        "conditions":[
            "Two active voters, one remote ingress. Serial stage model only. Residual must cover validation, remaining transport, persistence, majority application and reply.",
            "32 us per protected step is illustrative, not observed. A mark alone requires a complete previously durable, independently available serving record. Never hide prior holes or a ninth unresolved position.",
            "No rate or residual is power-loss or placement evidence. No simulated step replaces the measured clock."
        ]}),
    )
}

#[test]
fn a_small_mark_does_not_include_its_prerequisite() {
    assert_eq!(
        slack(75_520, &[20_480], 10)["remaining_with_32us_per_step_ns"],
        27_136
    );
    assert_eq!(
        slack(75_520, &[16_384, 4096], 10)["remaining_with_32us_per_step_ns"],
        Value::Null
    );
    assert_eq!(
        slack(75_520, &[20_480, 64], 25)["remaining_with_32us_per_step_ns"],
        4_945
    );
    assert_eq!(
        slack(75_520, &[64], 10)["remaining_with_32us_per_step_ns"],
        43_468
    );
    assert_eq!(slack(75_520, &[20_480], 1)["remaining_ns"], Value::Null);
}
