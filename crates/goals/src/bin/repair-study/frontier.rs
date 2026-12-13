use super::{Result, codec::Layout};
use qoredb_goals::{
    TaskKey,
    repair_space::{self, Plan},
};
use serde_json::{Value, json};

fn cheapest(report: &repair_space::Loss, skip: Option<usize>) -> Option<u8> {
    report
        .frontier
        .iter()
        .filter(|f| skip.is_none_or(|i| f.counts[i] == 0))
        .map(|f| f.counts.iter().sum())
        .min()
}

pub fn check(layout: Layout, data: &[u8]) -> Result<Value> {
    let plan = Plan {
        schema: "qoredb-goals/repair-space/v1".into(),
        task: TaskKey::new("qoredb.multi-pb", "zone-repair-frontier"),
        rows: layout.rows(),
    };
    let report = repair_space::search(&serde_json::to_vec(&plan)?)?;
    if !report.any_two {
        return Err("correlated loss".into());
    }
    let encoded = layout.encode(data)?;
    let mut witnesses = 0;
    let mut pairs = 0;
    let mut singles = 0;
    for i in 0..4 {
        for j in i..4 {
            let masks = std::array::from_fn::<_, 4, _>(|z| {
                if z == i || z == j {
                    (1u8 << encoded[z].len()) - 1
                } else {
                    0
                }
            });
            let input = selected(&encoded, masks);
            let actual = layout.decode(&input);
            if i != j {
                if actual? != data {
                    return Err("pair disagrees".into());
                }
                pairs += 1;
            } else if matches!(layout, Layout::Four) {
                if actual? != data {
                    return Err("bad copy".into());
                }
            } else if actual.is_ok() {
                return Err("accepted underdetermined data".into());
            } else {
                singles += 1;
            }
        }
        let row = &report.losses[i];
        for f in &row.frontier {
            if layout.repair(i, &selected(&encoded, f.masks))? != encoded[i] {
                return Err("frontier did not restore exact bytes".into());
            }
            witnesses += 1;
        }
        for skip in [None, Some(0), Some(1), Some(2), Some(3)] {
            if skip == Some(i) {
                continue;
            }
            for rotation in 0..6 {
                let recipe = layout.recipe(i, skip, rotation)?;
                if cheapest(row, skip) != Some(recipe.len() as u8) {
                    return Err("recipe above finite access floor".into());
                }
                let mut masks = [0u8; 4];
                for &(zone, packet) in &recipe {
                    if zone >= 4
                        || zone == i
                        || Some(zone) == skip
                        || packet >= encoded[zone].len()
                        || masks[zone] & (1 << packet) != 0
                    {
                        return Err("bad raw witness".into());
                    }
                    masks[zone] |= 1 << packet;
                }
                if layout.repair(i, &selected(&encoded, masks))? != encoded[i] {
                    return Err("wrong repair recipe".into());
                }
            }
        }
    }
    Ok(
        json!({"layout":layout,"plan":plan,"report":report,"witnesses":witnesses,
        "decoded_pairs":pairs,"rejected_singletons":singles}),
    )
}

fn selected(packets: &[Vec<Vec<u8>>; 4], masks: [u8; 4]) -> Vec<(usize, usize, Vec<u8>)> {
    let mut v = vec![];
    for (i, zone) in packets.iter().enumerate() {
        for (p, data) in zone.iter().enumerate() {
            if masks[i] & (1 << p) != 0 {
                v.push((i, p, data.clone()));
            }
        }
    }
    v
}
