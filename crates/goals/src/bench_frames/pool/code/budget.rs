//! Replay the observed worst resource demands, not an assumption of uniform balance.
use super::*;
use recovery::Work;

#[derive(Clone, Copy)]
pub(super) struct Prices {
    pub logical: u64,
    pub retained: u64,
    pub catalog: u64,
    pub movement: u64,
    pub scans: u64,
    pub points: u64,
}

impl Prices {
    pub(super) fn row(&self, losses: &[&Work], pb: u64) -> Value {
        let scale = |n: u64, days: u64| {
            (pb as u128 * 1_000_000_000_000_000 * n as u128)
                .div_ceil(u128::from(self.logical) * 86400 * u128::from(days)) as u64
        };
        let peak = |f: fn(&Work) -> u64| losses.iter().map(|w| f(w)).max().expect("ordered losses");
        let donor = scale(peak(|w| w.read_bytes), 7);
        // Four surviving slots can feed two replacement slots.
        let link_floor = donor.div_ceil(8);
        let walk = scale(peak(|w| w.catalog_passes) * self.catalog, 7);
        let write = scale(peak(|w| w.written_bytes), 7);
        let readback = scale(peak(|w| w.readback_bytes), 7);
        let link = scale(
            peak(|w| *w.source_to_target.iter().flatten().max().unwrap()),
            7,
        );
        let source = scale(
            peak(|w| {
                w.source_to_target
                    .iter()
                    .map(|s| s.iter().sum())
                    .max()
                    .unwrap()
            }),
            7,
        );
        let audit = scale(self.retained + self.catalog, 30);
        let traffic = self.movement + self.scans + self.points;
        let online = donor + walk + audit + traffic;
        let target = write + readback;
        let shared = online + target;
        let usable = 4_000_000_000 * pb;
        let dedicated = 2_000_000_000 * pb;
        let full = 800_000_000 * pb;
        let reduced = full / 4;
        let split = online <= usable && target <= dedicated;
        let fungible = shared <= usable + dedicated;
        json!({"pb":pb,"audit_bps":audit,"donor_bps":donor,"repair_catalog_bps":walk,
            "largest_source_bps":source,"link_bps":link,"ideal_link_floor_bps":link_floor,
            "ideal_fits_reduced_link":link_floor<=reduced,"write_bps":write,"readback_bps":readback,
            "movement_bps":self.movement,"scan_bps":self.scans,"point_bps":self.points,
            "foreground_bps":traffic,"online_bps":online,"target_bps":target,
            "shared_bps":shared,"shared_budget_bps":usable,"extra_target_budget_bps":dedicated,
            "equal_total_budget_bps":usable+dedicated,
            "full_link_bps":full,"reduced_link_bps":reduced,
            "fits_shared_full":shared<=usable && link<=full,
            "fits_shared_reduced":shared<=usable && link<=reduced,
            "fits_equal_total_full":fungible && link<=full,"fits_equal_total_reduced":fungible && link<=reduced,
            "fits_split_full":split && link<=full,"fits_split_reduced":split && link<=reduced})
    }
}

pub(super) fn price(
    pair: &Pair<'_>,
    original: &Publication,
    rows: &[Rebuild],
    passes: &[Value],
) -> Result<Value> {
    ensure(
        rows.len() == 12 && passes.len() == 8,
        "incomplete loss calendar",
    )?;
    let t = &pair.reference;
    let inv = t.inv;
    let logical = inv.transactions * t.case.plan.payload_bytes as u64;
    let input = original.compact["input_bytes"]
        .as_u64()
        .expect("checked sealing charge");
    let record = |width: u64| 116 + 36 * width;
    let mut previous = 0;
    let mut point_catalog = 0;
    let mut catalog = 0;
    for item in t.items {
        let n = item.end - previous;
        point_catalog += n * record(n);
        catalog += record(n);
        previous = item.end;
    }
    ensure(
        catalog == 76 * inv.ranges + original.proof_bytes,
        "catalog proof charge inconsistent",
    )?;
    let h = share(t.items);
    let bytes = inv.object_bytes;
    let mut result = json!({"logical_growth_bps":100_000_000,"logical_point_bps":200_000_000,
        "logical_scan_bps":64_000_000,"catalog_bytes":catalog,"point_catalog_bytes":point_catalog,
        "assumptions":"fixed placement fractions; given proof touches; shared vs additional target channel; no audit sharing or service qualification"});
    for (kind, retained, scan) in [("triple", 3 * bytes, bytes), ("coded", 4 * h, 2 * h)] {
        let losses: Vec<_> = rows
            .iter()
            .map(|r| if kind == "coded" { &r.coded } else { &r.triple })
            .collect();
        for loss in &losses {
            ensure(
                loss.read_bytes == loss.source_to_target.iter().flatten().sum::<u64>()
                    && loss.written_bytes == loss.readback_bytes
                    && if kind == "coded" {
                        loss.written_bytes == h && loss.read_bytes == 2 * h
                    } else {
                        loss.written_bytes == loss.read_bytes
                    },
                "repair flow conservation failed",
            )?;
        }
        let points = passes
            .iter()
            .map(|r| {
                r[kind]["counters"]["read_bytes"]
                    .as_u64()
                    .ok_or_else(|| GoalError::Invalid("missing point cost".into()))
            })
            .collect::<Result<Vec<_>>>()?;
        let point = *points.iter().max().expect("eight passes");
        ensure(
            points.iter().all(|n| *n == point) && point >= inv.frame_bytes,
            "outage changed the required spans or skipped verified bytes",
        )?;
        let per = |traffic: u64, n: u64| {
            (u128::from(traffic) * u128::from(n)).div_ceil(u128::from(logical)) as u64
        };
        let prices = Prices {
            logical,
            retained,
            catalog,
            movement: per(100_000_000, 2 * input + 2 * bytes + 2 * retained + catalog),
            scans: per(64_000_000, scan + catalog),
            points: per(200_000_000, point + point_catalog),
        };
        result[kind] = json!([2, 10, 50].map(|pb| prices.row(&losses, pb)));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_extra_target_channel_is_not_free_bandwidth() {
        let mut flow = Work {
            read_bytes: 75,
            written_bytes: 75,
            readback_bytes: 75,
            catalog_passes: 2,
            ..Default::default()
        };
        for row in &mut flow.source_to_target[2..5] {
            row[0] = 25;
        }
        let test = Prices {
            logical: 100,
            retained: 300,
            catalog: 1,
            movement: 1_000_000_000,
            scans: 64_000_000,
            points: 200_000_000,
        };
        let r = test.row(&[&flow], 2);
        assert_eq!(r["fits_split_full"], false);
        assert_eq!(r["fits_shared_full"], false);
        assert_eq!(r["fits_equal_total_full"], true);
        assert_eq!(r["equal_total_budget_bps"], 12_000_000_000u64);
    }

    #[test]
    fn a_separate_target_does_not_erase_its_charge_or_the_link_limit() {
        let mut flow = Work {
            read_bytes: 100,
            written_bytes: 50,
            readback_bytes: 50,
            catalog_passes: 1,
            ..Default::default()
        };
        flow.source_to_target[2][0] = 25;
        flow.source_to_target[3][0] = 25;
        flow.source_to_target[4][1] = 25;
        flow.source_to_target[5][1] = 25;
        let test = Prices {
            logical: 100,
            retained: 200,
            catalog: 1,
            movement: 800_000_000,
            scans: 64_000_000,
            points: 200_000_000,
        };
        let row = test.row(&[&flow], 2);
        assert_eq!(row["fits_shared_full"], false);
        assert_eq!(row["fits_split_full"], true);
        assert_eq!(row["fits_split_reduced"], false);
        assert_eq!(row["ideal_link_floor_bps"], 413_359_789);
        assert_eq!(row["ideal_fits_reduced_link"], false);
        assert_eq!(
            row["target_bps"],
            2 * 1_000_000_000_000_000u64.div_ceil(604800)
        );
        assert_eq!(
            row["repair_catalog_bps"],
            20_000_000_000_000u64.div_ceil(604800)
        );
        assert_eq!(
            row["shared_bps"],
            row["target_bps"].as_u64().unwrap() + row["online_bps"].as_u64().unwrap()
        );
        flow.source_to_target[2][0] = 50;
        flow.source_to_target[3][0] = 0;
        assert_eq!(test.row(&[&flow], 2)["fits_split_full"], false);
    }
}
