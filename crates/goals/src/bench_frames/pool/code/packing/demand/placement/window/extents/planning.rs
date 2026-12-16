//! Planning sensitivities, not measured filesystem or network traffic.
use super::*;

const PAGE: u64 = 4096;
/// Extent digest, preceding endpoint, version/count and directory digest.
const HEADER: u64 = 80;
/// Encoded length (u32) and four one-byte role slots.
const RECORD: u64 = 8;
/// Pointer to the shared directory in each existing proof.
const ENDPOINT: u64 = 8;
/// The per-range reference the shared directory replaces.
const REFERENCE: u64 = 76;
const UTILIZATION: u64 = 80;

pub(super) struct Input {
    pub ranges: u64,
    /// Ranges per physical extent, in order, as verified by the inventory.
    pub counts: Vec<u64>,
    /// Sum of verified half-shard lengths; every group stores this much.
    pub group_bytes: u64,
    pub logical: u64,
    pub history_bytes: u64,
    pub repair_seconds: u64,
    pub shared_bps: u64,
    pub link_bps: u64,
    pub peak_bytes: u64,
    pub observed_shared_bps: u64,
    pub shifted_bps: Option<u64>,
    pub observed_link_bps: u64,
    pub writes: staging::Writes,
}

fn narrow(n: u128) -> Result<u64> {
    u64::try_from(n).map_err(|_| GoalError::Invalid("planning arithmetic overflow".into()))
}

fn block(n: u64) -> u64 {
    n.div_ceil(PAGE) * PAGE
}

fn rate(bytes: u64, i: &Input) -> Result<u64> {
    ensure(
        i.logical > 0 && i.repair_seconds > 0 && i.history_bytes > 0,
        "planning needs a positive payload, interval and history",
    )?;
    narrow(
        (u128::from(bytes) * u128::from(i.history_bytes))
            .div_ceil(u128::from(i.logical) * u128::from(i.repair_seconds)),
    )
}

/// Provision so that the same load still fits at the declared utilization.
fn provision(required: u64) -> Result<u64> {
    narrow((u128::from(required) * 100).div_ceil(u128::from(UTILIZATION)))
}

fn headroom(required: u64, budget: u64) -> (bool, u64) {
    let fits = u128::from(required) * 100 <= u128::from(budget) * u128::from(UTILIZATION);
    let usable = (u128::from(budget) * u128::from(UTILIZATION) / 100) as u64;
    (fits, required.saturating_sub(usable))
}

fn budget_row(i: &Input) -> Result<Value> {
    ensure(
        i.group_bytes > 0
            && (1..=255).contains(&i.ranges)
            && i.counts.len() <= i.ranges as usize
            && i.counts.iter().all(|n| (1..=256).contains(n))
            && i.counts.iter().sum::<u64>() == i.ranges,
        "planning needs the verified ranges and group bytes",
    )?;
    let floor = i.group_bytes.div_ceil(4);
    let (floor_bps, observed_bps) = (rate(floor, i)?, rate(i.peak_bytes, i)?);
    ensure(
        (floor..=i.group_bytes).contains(&i.peak_bytes) && observed_bps == i.observed_link_bps,
        "planning disagrees with the measured peak or the declared link rate",
    )?;
    let (link_fits, link_missing) = headroom(observed_bps, i.link_bps);
    let (floor_fits, _) = headroom(floor_bps, i.link_bps);
    let (shared_fits, shared_missing) = headroom(i.observed_shared_bps, i.shared_bps);
    Ok(
        json!({"utilization_percent":UTILIZATION,"group_bytes":i.group_bytes,
        "pairs":4,"even_split_floor_bytes":floor,"observed_peak_bytes":i.peak_bytes,
        "link_floor_bps":floor_bps,"link_observed_bps":observed_bps,"link_budget_bps":i.link_bps,
        "shared_observed_bps":i.observed_shared_bps,"shared_budget_bps":i.shared_bps,
        "minimum_provisioned_link_bps":provision(observed_bps)?,
        "minimum_provisioned_link_at_floor_bps":provision(floor_bps)?,
        "minimum_provisioned_shared_bps":provision(i.observed_shared_bps)?,
        "shared_schedule":"independent audit and replacement",
        "rescheduled_shared_bps":i.shifted_bps,
        "minimum_rescheduled_shared_bps":i.shifted_bps.map(provision).transpose()?,
        "link_floor_within_headroom":floor_fits,"link_observed_within_headroom":link_fits,
        "shared_observed_within_headroom":shared_fits,
        "missing_link_bps":link_missing,"missing_shared_bps":shared_missing,
        "fits_model_only":link_fits && shared_fits}),
    )
}

fn directory_row(i: &Input) -> Result<Value> {
    let extents = i.counts.len() as u64;
    let direct_retained = REFERENCE * i.ranges;
    let shared_retained = HEADER * extents + (RECORD + ENDPOINT) * i.ranges;
    let shared_pages = i
        .counts
        .iter()
        .map(|n| block(HEADER + RECORD * n))
        .collect::<Vec<_>>();
    let shared_sweep = ENDPOINT * i.ranges + shared_pages.iter().sum::<u64>();
    let direct_sweep = REFERENCE * i.ranges;
    let largest = *i.counts.iter().max().expect("non-empty extents");
    let shared_cold = block(ENDPOINT) + block(HEADER + RECORD * largest);
    let shared_hot = ENDPOINT + HEADER + RECORD * largest;
    let direct_cold = block(REFERENCE);
    let signed =
        |a: u64, b: u64| i64::try_from(a).unwrap_or(i64::MAX) - i64::try_from(b).unwrap_or(0);
    Ok(json!({"assumptions":[
        "80 B per extent: 32 B extent digest, 8 B preceding endpoint, 8 B version/count, 32 B checksum",
        "8 B per range: 32-bit encoded length and four one-byte role slots",
        "8 B directory pointer embedded in the proof instead of the 76 B direct reference",
        "sweep: stream embedded bytes plus each separate 4096 B directory page once",
        "cold point: one proof page plus any separate directory pages",
        "hot point: embedded bytes plus the largest resident directory for checked prefix offsets; no derived index"],
        "ranges":i.ranges,"extents":extents,"largest_extent":largest,"page_bytes":PAGE,
        "direct":{"retained_bytes":direct_retained,"hot_point_bytes":REFERENCE,
            "cold_point_bytes":direct_cold,"sweep_bytes":direct_sweep},
        "shared":{"retained_bytes":shared_retained,"hot_point_bytes":shared_hot,
            "cold_point_bytes":shared_cold,"sweep_bytes":shared_sweep},
        "shared_pages":shared_pages,
        "retained_saving_bytes":signed(direct_retained,shared_retained),
        "sweep_saving_bytes":signed(direct_sweep,shared_sweep),
        "cold_point_saving_bytes":signed(direct_cold,shared_cold),
        "hot_point_saving_bytes":signed(REFERENCE,shared_hot),
        "ranges_per_directory_page":(PAGE-HEADER)/RECORD,
        "planning_only":true}))
}

pub(super) fn plan(i: &Input) -> Result<Value> {
    let budget = budget_row(i)?;
    let directory = directory_row(i)?;
    Ok(json!({"planning_only":true,"qualification":"none",
        "logical_bytes":i.logical,"history_bytes":i.history_bytes,
        "repair_seconds":i.repair_seconds,"budget":budget,"directory":directory,
        "writes":i.writes.row(),
        "effect":{"submitted_write_only":true,"readback_unchanged":true,
            "file_count_unchanged":true,"link_floor_unchanged":true,
            "changes":["submitted write bytes inside the repaired extent file"],
            "does_not_change":["whole-file readback and donor reads",
                "the direct repair-link floor and its even-split bound",
                "the assigned file count","catalog, proof or directory bytes"]}}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(ranges: u64, counts: Vec<u64>) -> Input {
        let mut result = Input {
            ranges,
            counts,
            group_bytes: 154_036,
            logical: 368_640,
            history_bytes: 2_000_000_000_000_000,
            repair_seconds: 604_800,
            shared_bps: 8_000_000_000,
            link_bps: 400_000_000,
            peak_bytes: 40_583,
            observed_shared_bps: 9_171_000_000,
            observed_link_bps: 0,
            shifted_bps: Some(7_336_216_975),
            writes: staging::credit(45_597, 1_523, Some((1_523, 4_096))),
        };
        result.observed_link_bps = rate(result.peak_bytes, &result).unwrap();
        result
    }

    #[test]
    fn shared_directory_saves_retained_bytes_but_can_cost_sweep_bytes() {
        let wide = directory_row(&input(64, vec![32, 32])).unwrap();
        assert_eq!(wide["direct"]["retained_bytes"], json!(4_864));
        assert_eq!(wide["shared"]["retained_bytes"], json!(1_184));
        assert_eq!(wide["retained_saving_bytes"], json!(3_680));
        assert_eq!(wide["shared"]["hot_point_bytes"], json!(344));
        assert_eq!(wide["sweep_saving_bytes"], json!(-3_840));
        assert_eq!(wide["cold_point_saving_bytes"], json!(-4096));
        assert_eq!(wide["ranges_per_directory_page"], json!(502));

        let single = directory_row(&input(64, vec![64])).unwrap();
        assert_eq!(single["shared"]["retained_bytes"], json!(1_104));
        assert_eq!(single["shared"]["sweep_bytes"], json!(4_608));
        assert_eq!(single["sweep_saving_bytes"], json!(256));

        let tiny = directory_row(&input(1, vec![1])).unwrap();
        assert_eq!(tiny["retained_saving_bytes"], json!(-20));
        assert_eq!(tiny["cold_point_saving_bytes"], json!(-4096));
    }

    #[test]
    fn a_cold_point_needs_both_the_proof_and_its_directory() {
        let wide = directory_row(&input(255, vec![255])).unwrap();
        assert_eq!(wide["shared"]["cold_point_bytes"], json!(8_192));
        assert_eq!(wide["direct"]["cold_point_bytes"], json!(4_096));
        assert!(plan(&input(2, vec![0, 2])).is_err());
        assert!(plan(&input(2, vec![u64::MAX, 3])).is_err());
        assert_eq!(headroom(u64::MAX, u64::MAX), (false, u64::MAX / 5));
    }

    #[test]
    fn the_even_split_floor_is_normalized_before_any_headroom_claim() {
        let row = budget_row(&input(64, vec![32, 32])).unwrap();
        assert_eq!(row["even_split_floor_bytes"], json!(38_509));
        let floor = row["link_floor_bps"].as_u64().unwrap();
        assert!((345_000_000..346_000_000).contains(&floor), "{floor}");
        let observed = row["link_observed_bps"].as_u64().unwrap();
        assert!(observed > floor);
        assert_eq!(row["link_floor_within_headroom"], json!(false));
        assert_eq!(row["link_observed_within_headroom"], json!(false));
        assert_eq!(row["shared_observed_within_headroom"], json!(false));
        assert_eq!(
            row["minimum_provisioned_link_bps"].as_u64().unwrap(),
            provision(observed).unwrap()
        );
        assert!(row["minimum_provisioned_link_bps"].as_u64().unwrap() > observed);
        assert!(row["missing_link_bps"].as_u64().unwrap() > 0);
    }

    #[test]
    fn a_smaller_repair_peak_can_pass_and_mismatched_arithmetic_fails() {
        let mut small = input(64, vec![32, 32]);
        small.peak_bytes = 38_509;
        small.observed_link_bps = rate(38_509, &small).unwrap();
        let row = budget_row(&small).unwrap();
        assert_eq!(row["link_observed_within_headroom"], json!(false));
        let mut fits = small;
        fits.peak_bytes = 1_000;
        fits.observed_link_bps = rate(1_000, &fits).unwrap();
        assert!(budget_row(&fits).is_err());
        fits.group_bytes = 4_000;
        let row = budget_row(&fits).unwrap();
        assert_eq!(row["link_observed_within_headroom"], json!(true));
        fits.observed_link_bps += 1;
        assert!(budget_row(&fits).is_err());
        assert!(budget_row(&input(64, vec![32])).is_err());
        assert!(plan(&input(64, vec![32])).is_err());
    }

    #[test]
    fn a_stage_changes_writes_only_and_says_so() {
        let row = plan(&input(64, vec![32, 32])).unwrap();
        assert_eq!(row["effect"]["submitted_write_only"], json!(true));
        assert_eq!(row["effect"]["link_floor_unchanged"], json!(true));
        assert_eq!(row["writes"]["credited"], json!(true));
        assert_eq!(row["writes"]["submitted_reduction_bytes"], json!(44_074));
        assert_eq!(row["writes"]["blocks_4k_reduction"], json!(45_056));
        assert_eq!(
            row["budget"]["minimum_provisioned_shared_bps"].as_u64(),
            Some(provision(9_171_000_000).unwrap())
        );
    }
}
