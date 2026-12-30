use super::count::{PER_DAY, RAM, Shape};
use serde_json::{Value, json};

const DAY: u64 = 86400;
const WEEK: u64 = 7 * DAY;
const MONTH: u64 = 30 * DAY;
const QUERY: u64 = 180_100 * 512;

// Recompute the two binding failure prices, never use one class's
// spare margin to pay for a different simultaneous outage.
fn base(pb: u64, pair_hits_r: bool) -> u64 {
    let g = 136_020_800u128;
    let home = g * u128::from(DAY);
    let frames = u128::from(pb) * 1_000_000_000;
    let old = frames - 8_640_000;
    let x3 = 3 * (900 * 1024 + 100_352 + 57_600) + 901 * 256;
    let y3 = 3 * 1801 * 128;
    let cold3 = old * (x3 + y3);
    let nonpoint =
        6400 * 1801 + 10 * g + 200 * 1800 * 250 + 2 * (frames * 1_360_208).div_ceil(86_400_000);
    let queries =
        512 * (if pair_hits_r {
            200_000 * 3 + 180_100 * 3
        } else {
            200_000 * 5 + 180_100
        }) + 192_000_000;
    let week = u128::from(WEEK);
    let month = u128::from(MONTH);
    let den = 288 * 30 * week;
    let steady = (nonpoint + queries + g) * den + 1400 * (x3 + y3) * (den / 9);
    let audit = (36 * home + 7 * cold3) * (den / (9 * month));
    let skew = if pair_hits_r { 4 * y3 * old } else { x3 * old };
    // cold3 is three times C. In units of C/96 the two target
    // passes cost 28 and the ordinary source reads cost 18.
    let repair = (864 * home + (28 + 18) * cold3 + skew) * (den / (288 * week));
    (steady + audit + repair).div_ceil(den).try_into().unwrap()
}

fn packed(n: u64, runs: u64) -> u64 {
    let width = u64::from(64 - (runs - 1).leading_zeros());
    let cells = 3 * (7 * n).div_ceil(15).max(8);
    20 + (cells * width).div_ceil(8)
}

// Separate paper prices from the tiny bounded encoder used by FILES.
// Four independent protected copies and one replacement; this is not
// a replication protocol or a funded design.
fn charge(n: u64, runs: u64, extra_reads: u64, spare: u64) -> Value {
    let map = packed(n, runs);
    let input = 16 * n;
    let write_and_check = (8 * map).div_ceil(DAY);
    let verify = (4 * map).div_ceil(MONTH);
    let replace = (3 * map).div_ceil(WEEK);
    let free = write_and_check + verify + replace + extra_reads;
    let with_keys = free + input.div_ceil(DAY);
    json!({"mapped_members":n,"labels":runs,"encoded_one":map,"resident_four":4*map,
        "installation_peak_two_generations":8*map,"daily_key_input":input,
        "write_readback_bps":write_and_check,"audit_bps":verify,"replace_bps":replace,
        "extra_probes_bps":extra_reads,"total_free_build_bps":free,"total_with_ids_bps":with_keys,
        "remaining_bps":spare.checked_sub(with_keys),
        "per_search":spare.checked_sub(with_keys).map(|b|b/100),
        "resident_excluded_even_without_scratch":4*map>RAM})
}

// Price the *change* between adjacent full days, not just one full
// build. Grant ideal incremental inputs to the control. The dense
// mapper gets its assumed width even beyond the fixture's u8 labels.
pub fn horizon() -> Value {
    let mut rows = vec![];
    for days in [7, 8, 9, 16, 64, 128, 255, 256, 257, 1024, 4096, 65536] {
        let before = packed(PER_DAY * (days - 1), days - 1);
        let after = packed(PER_DAY * days, days);
        let delta = after - before;
        let daily_map_cost = (8 * after).div_ceil(DAY);
        let added_floor = (8 * delta).div_ceil(DAY);
        let old_keys = 16 * PER_DAY * (days - 1);
        rows.push(json!({"days":days,"unencoded_member_bytes":old_keys,
            "packed_bytes":after,"delta_bytes":delta,
            "extra_capacity_write_and_verify_bps":added_floor,
            "refresh_all_write_and_verify_bps":daily_map_cost,
            "fixture_label_width_exceeded":days>255}));
    }
    Value::Array(rows)
}

pub fn screen(pb: u64, daily: Shape) -> Value {
    let p = base(pb, false);
    let r = base(pb, true);
    assert_eq!(
        (p, r),
        if pb == 2 {
            (7_894_820_443, 7_866_405_990)
        } else {
            (27_085_326_529, 27_024_625_186)
        }
    );
    let cap = pb * 4_000_000_000;
    let limit = |start: u64, step: u64| {
        let n = 1 + (cap - start) / step;
        assert!(start + (n - 1) * step <= cap && start + n * step > cap);
        n
    };
    let direct = limit(p, QUERY);
    let all_hard = limit(r, 3 * QUERY);
    let staggered = limit(r, QUERY);
    let optimistic = direct.min(staggered);
    if pb == 2 {
        assert_eq!((direct, all_hard, staggered), (2, 1, 2));
    }
    assert!(daily.min_candidates(1) > optimistic);
    let fresh = daily.fresh_bits(direct, 180_100);
    assert!(fresh > 8 * RAM);
    let spare = cap - p.max(r);
    let n = daily.total();
    let sorted = 16 * n + (n * u64::from(64 - (daily.runs() - 1).leading_zeros())).div_ceil(8);
    let new_day = 16 * PER_DAY;
    let delta_charge = charge(7 * PER_DAY, 7, QUERY, spare);
    // A genuinely incremental mapper might not reread the six old
    // days. Give it the same packed output, with just new ID input.
    let incremental =
        delta_charge["total_free_build_bps"].as_u64().unwrap() + new_day.div_ceil(DAY);
    let remaining = spare.checked_sub(incremental);
    if pb == 2 {
        assert!(remaining.is_some());
        assert!(delta_charge["remaining_bps"].is_null());
    }
    json!({"p_failure":p,"r_failure":r,"cap_bps":cap,"spare_bps":spare,
        "max_direct_p":direct,"max_all_hard_r":all_hard,"max_staggered_r":staggered,
        "optimistic_all_losses":optimistic,"bits_at_optimistic_cap":daily.floor(optimistic,0),
        "fresh_batch_min_bytes":fresh.div_ceil(8),
        "direct_extra_bps":QUERY,"max_search_bytes_under_one":spare/100,
        "raw_sorted_names_and_labels_bytes":sorted,"one_bit_per_member_bytes":n.div_ceil(8),
        "all_daily_runs_direct_probe_bps":QUERY*daily.runs(),
        "daily":charge(n,daily.runs(),0,spare),"compact_base":charge(n,8,0,spare),
        "delta_only_with_free_base":delta_charge,
        "delta_incremental_id_input_bps":incremental,"delta_incremental_spare_bps":remaining,
        "delta_incremental_max_bytes_per_search":remaining.map(|b|b/100)})
}
