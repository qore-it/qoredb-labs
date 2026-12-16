use super::*;

#[derive(Serialize)]
pub(super) struct Links {
    pub first_peak: u64,
    pub balanced_peak: u64,
    pub lower_bound: u64,
    member_bounds: [u64; 8],
    first_loads: [[u64; 8]; 8],
    balanced_loads: [[u64; 8]; 8],
    modeled: Vec<Value>,
}

#[derive(Copy, Clone)]
struct Bound {
    sample: u64,
    forced: u64,
    helpers: u64,
}

// Every object whose two possible donors lie inside S must be served by S.
fn bound(items: &[Object], target: usize) -> Bound {
    let mut must = [0u64; 256];
    let mut peak = 0;
    for o in items.iter().filter(|o| o.slots.contains(&target)) {
        peak = peak.max(o.bytes);
        let mask = o
            .slots
            .iter()
            .filter(|&&s| s != target)
            .fold(0usize, |m, s| m | (1 << s));
        must[mask] += o.bytes;
    }
    for bit in 0..8 {
        let flag = 1 << bit;
        for set in 1usize..256 {
            if set & flag != 0 {
                must[set] += must[set ^ flag];
            }
        }
    }
    let mut b = Bound {
        sample: peak,
        forced: 0,
        helpers: 1,
    };
    for (set, &bytes) in must.iter().enumerate().skip(1) {
        let width = u64::from(set.count_ones());
        if bytes * b.helpers > b.forced * width {
            b.forced = bytes;
            b.helpers = width;
        }
    }
    b.sample = b.sample.max(b.forced.div_ceil(b.helpers));
    b
}

fn loads(rows: &[Value], min: &[u64; 8]) -> Result<[[u64; 8]; 8]> {
    let mut matrix = [[0; 8]; 8];
    ensure(rows.len() == 8, "not all eight losses tested")?;
    for (i, row) in rows.iter().enumerate() {
        matrix[i] = serde_json::from_value(row["donor_bytes"].clone())?;
        let charged = matrix[i].iter().sum::<u64>();
        let largest = *matrix[i].iter().max().expect("eight donors");
        ensure(
            row["member"] == i
                && row["lost_bytes"] == charged
                && matrix[i][i] == 0
                && largest >= min[i],
            "measured recovery contradicts the donor bound",
        )?;
    }
    Ok(matrix)
}

pub(super) fn links(
    items: &[Object],
    logical: u64,
    first: &[Value],
    balanced: &[Value],
) -> Result<Links> {
    let expected = simulate(items, logical);
    let first_loads = loads(first, &expected.member_bounds)?;
    let balanced_loads = loads(balanced, &expected.member_bounds)?;
    ensure(
        first_loads == expected.first_loads && balanced_loads == expected.balanced_loads,
        "measured pages did not carry the prior donor loads",
    )?;
    Ok(expected)
}

pub(super) fn simulate(items: &[Object], logical: u64) -> Links {
    let bounds = std::array::from_fn(|i| bound(items, i));
    let member_bounds = bounds.map(|b| b.sample);
    let lower_bound = *member_bounds.iter().max().expect("eight targets");
    let mut first_loads = [[0; 8]; 8];
    let mut balanced_loads = [[0; 8]; 8];
    for o in items {
        for member in o.slots {
            let mut helpers = o.slots.into_iter().filter(|&s| s != member);
            let a = helpers.next().expect("first helper");
            let b = helpers.next().expect("second helper");
            first_loads[member][a] += o.bytes;
            let load = &mut balanced_loads[member];
            load[if load[a] <= load[b] { a } else { b }] += o.bytes;
        }
    }
    let peak = |matrix: &[[u64; 8]; 8]| *matrix.iter().flatten().max().expect("nonempty matrix");
    let (first_peak, balanced_peak) = (peak(&first_loads), peak(&balanced_loads));
    let modeled = [2, 10, 50]
        .into_iter()
        .map(|pb: u64| {
            let rate = |n: u64| {
                (pb as u128 * 1_000_000_000_000_000 * n as u128).div_ceil(logical as u128 * 604800)
            };
            let quarter = pb * 200_000_000;
            let floor = bounds
                .iter()
                .map(|b| {
                    (pb as u128 * 1_000_000_000_000_000 * b.forced as u128)
                        .div_ceil(logical as u128 * 604800 * b.helpers as u128)
                })
                .max()
                .expect("eight targets");
            json!({"pb":pb,"first_bps":rate(first_peak),"balanced_bps":rate(balanced_peak),
            "lower_bound_bps":floor,"quarter_bps":quarter,
            "first_fits_link_only":rate(first_peak)<=quarter as u128,
            "balanced_fits_link_only":rate(balanced_peak)<=quarter as u128})
        })
        .collect();
    Links {
        first_peak,
        balanced_peak,
        lower_bound,
        member_bounds,
        first_loads,
        balanced_loads,
        modeled,
    }
}

pub(super) fn service(input: u64, inv: &Inventory, model: &Value, links: &Links) -> Value {
    let logical = model["external_payload_bytes"]
        .as_u64()
        .expect("pool model");
    let growth = 100_000_000u64;
    let point = 200_000_000u64;
    let scan = 64_000_000u64;
    let ingest = ((2 * input + 8 * inv.object_bytes) * growth).div_ceil(logical);
    let reads = (point * inv.frame_bytes + scan * inv.object_bytes).div_ceil(logical);
    let prices:Vec<_>=links.modeled.iter().enumerate().map(|(i,link)|{
        let member=&model["pool"]["encoded_member"][i];
        let pair=&model["pool"]["encoded_pair"][i];
        let usable=member["usable_bps"].as_u64().expect("modeled budget");
        let charge=|v:&Value|v["required_bps"].as_u64().expect("modeled floor")+ingest+reads;
        let recovery=member["required_bps"].as_u64().expect("member floor");
        let fits_link=link["balanced_fits_link_only"]==true;
        json!({"pb":link["pb"],"usable_bps":usable,"member_with_traffic_bps":charge(member),
            "pair_with_traffic_bps":charge(pair),"member_and_link_only":recovery<=usable && fits_link,
            "member_and_link_with_traffic":charge(member)<=usable && fits_link})
    }).collect();
    json!({"logical_growth_bps":growth,"logical_point_bps":point,"logical_scan_bps":scan,
        "movement_bps":ingest,"read_bps":reads,"shared_channel_sensitivity":prices})
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(slots: [usize; 3], bytes: u64) -> Object {
        Object {
            code_slots: None,
            name: String::new(),
            slots,
            bytes,
            end: 0,
        }
    }

    #[test]
    fn a_busy_pair_can_dominate_the_six_possible_helpers() {
        let mut items = vec![
            item([0, 2, 4], 43),
            item([2, 0, 4], 47),
            item([4, 2, 0], 51),
        ];
        assert_eq!(bound(&items, 0).sample, 71);
        assert_eq!(bound(&items, 7).sample, 0);
        items.push(item([0, 3, 6], 81));
        assert_eq!(bound(&items, 0).sample, 81);
    }

    #[test]
    fn overlapping_pair_constraints_are_counted_together() {
        let items = vec![
            item([1, 2, 4], 100),
            item([1, 2, 6], 100),
            item([1, 4, 6], 100),
            item([1, 6, 4], 100),
        ];
        assert_eq!(bound(&items, 1).sample, 134);
    }

    #[test]
    fn a_single_object_is_indivisible_but_its_scaled_donor_set_has_two_helpers() {
        let links = simulate(&[item([0, 2, 4], 99)], 99);
        assert_eq!(links.lower_bound, 99);
        assert_eq!(
            links.modeled[0]["lower_bound_bps"],
            2_000_000_000_000_000u64.div_ceil(2 * 604800)
        );
        assert_eq!(
            links.modeled[0]["first_bps"],
            2_000_000_000_000_000u64.div_ceil(604800)
        );
    }

    #[test]
    fn prior_pages_are_not_new_ties() {
        let items = vec![
            item([0, 2, 4], 10),
            item([0, 2, 4], 20),
            item([0, 4, 2], 15),
        ];
        let links = simulate(&items, 45);
        assert_eq!(links.first_loads[0], [0, 0, 30, 0, 15, 0, 0, 0]);
        assert_eq!(links.balanced_loads[0], [0, 0, 25, 0, 20, 0, 0, 0]);
        let mut pages: Vec<_> = links
            .first_loads
            .iter()
            .enumerate()
            .map(|(i, row)| {
                json!({
                    "member":i,"donor_bytes":row,"lost_bytes":row.iter().sum::<u64>()
                })
            })
            .collect();
        assert!(super::links(&items, 45, &pages, &pages).is_err());
        pages[0]["donor_bytes"] = json!([0, 0, 25, 0, 20, 0, 0, 0]);
        assert!(super::links(&items, 45, &pages, &pages).is_err());
    }
}
