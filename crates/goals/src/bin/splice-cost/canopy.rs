use super::*;
const PLAN: &[u8] = include_bytes!("../../../../../docs/research/edge-canopy.md");

fn price(grid: &Grid, placement: &Row, z: Policy, unit: u64, depth: u32) -> Result<Value> {
    let mut p = Pack::from(placement, unit, false)?.direct(false);
    let size = 4516 + 32 * u64::from(depth);
    let width = size.next_multiple_of(unit);
    let count = 1u64 << depth;
    p.data_width = width;
    p.allocated = 25 * width;
    p.units = (p.allocated * 4096).div_ceil(4160) + 576 + 64u64.div_ceil(count);
    p.read_increment = query(width) - BASE_Q;
    p.memory_bps += 3125000;
    let mut row = deploy(grid, placement, &p, z)?;
    let stars = (z.pb * 10000000000).div_ceil(9);
    let roots = stars.div_ceil(count);
    let resident = 64 * roots;
    let minimum = row["all_limit"]
        .as_u64()
        .map(|l| 64 * (stars * (1000000 - l)).div_ceil(1000000 * count));
    let groups=[9u64,5,1].map(|m|{
        let seconds=(9*count).div_ceil(100*m);
        let slow=(9000*count).div_ceil(100*m);
        json!({"bulk":m,"run_seconds":seconds,"slow_seconds":slow,"day":seconds<=86400,"slow_day":slow<=86400})
    });
    let object = row.as_object_mut().ok_or("invalid deployment")?;
    object.remove("placement");
    object.remove("resident_bytes");
    object.insert(
        "canopy".into(),
        json!({"depth":depth,"bytes":size,"width":width,
        "stars":stars,"roots":roots,"root_bytes":resident,"minimum_hot":minimum,
        "capacity":count,"fill":groups,"staging_per_copy":count*900000,
        "unsealed_bytes":count*25*width,"slot_slack":width-size}),
    );
    Ok(row)
}

pub(in crate::edge) fn generate(dir: &Path) -> Result<Value> {
    let spec: Value = serde_json::from_slice(SPEC)?;
    let grid = read(dir, &spec)?;
    let direct = fs::read(dir.join("direct-price.out"))?;
    let raw = fs::read(dir.join("canopy.out"))?;
    let physical: Value = serde_json::from_slice(&raw)?;
    if physical["extension_sha256"] != sha256_hex(PLAN)
        || physical["queries"] != 14400
        || !std::str::from_utf8(PLAN)?.contains(&sha256_hex(&direct))
    {
        return Err("unbound run or price".into());
    }
    let original: Value = serde_json::from_slice(&fs::read(dir.join("physical.out"))?)?;
    let mut rows: Vec<Row> = serde_json::from_value(original["rows"].clone())?;
    let placement = rows
        .iter_mut()
        .find(|r| r.name == "One-4608")
        .ok_or("missing shared bundle")?;
    let mut results = vec![];
    let layout = LayoutPrice {
        authority: "Log",
        siblings: 8,
        retire: false,
    };
    for pb in [2u64, 10] {
        let height = ((pb * 10000000000).div_ceil(9)).ilog2() + 1;
        for depth in 0..=height {
            for slow in [100, 25] {
                for unit in [512, 4096] {
                    for churn in [false, true] {
                        for replace in [false, true] {
                            let z = Policy {
                                layout,
                                replace,
                                churn,
                                raw: 1000000,
                                pb,
                                slow,
                            };
                            results.push(price(&grid, placement, z, unit, depth)?);
                        }
                    }
                }
            }
        }
    }
    Ok(
        json!({"schema":"qoredb-edge/canopy-cost/v1","qualification_evidence":false,"plan_sha256":sha256_hex(SPEC),
        "extension_sha256":sha256_hex(PLAN),"run_sha256":sha256_hex(&raw),"rows":results}),
    )
}

pub(crate) fn run(dir: &Path) -> Result<Value> {
    generate(dir)
}
