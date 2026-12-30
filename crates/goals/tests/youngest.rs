//! How often must an unordered single-probe index rewrite a member?
#[path = "youngest/finite.rs"]
mod finite;
#[path = "folio_pilot/logs.rs"]
mod logs;
#[path = "youngest/moment.rs"]
mod moment;

use moment::Calendar;
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};

const PLAN: &[u8] = include_bytes!("../../../docs/research/youngest-protocol.md");
const SHARD: &[u8] = include_bytes!("../../../docs/research/shoal-protocol.md");
const DAY: u128 = 180_100 * 86_400;
const RAM: u128 = 2_048_000_000_000;
const B: u128 = 21;

fn demand(cal: &Calendar, bits: u128, h: u128, exact: bool) -> Value {
    let Some((r, l)) = cal.floor(bits, h, exact) else {
        return json!({"static_excluded":true});
    };
    let occurrences = cal.n + r;
    let sectors = occurrences.div_ceil(B);
    let level = (sectors * 512 * 180_100).div_ceil(cal.n);
    json!({"static_excluded":false,"minimum_rewritten":r,"fraction_ppm":r*1_000_000/cal.n,
        "score_width":l,"cumulative_sectors":sectors,
        "levelized_index_output_bps":level,"levelized_coded_and_checked_triangle_bps":(sectors*512*180_100*14).div_ceil(cal.n*3)})
}
fn horizon(days: u128) -> Value {
    let cal = Calendar::new(days, DAY / B * B, B as u32);
    let min = cal.min_advice(DAY);
    if min > 0 {
        assert!(cal.floor(min - 1, DAY, false).unwrap().0 > 0);
    }
    assert_eq!(cal.floor(min, DAY, false).unwrap().0, 0);
    let slack = [99, 90, 75, 50].map(|fill| {
        let max_pages = cal.n * 100 / (B * fill);
        let (bits, once) = cal.slack(max_pages, DAY, 8 * RAM);
        let (_, four) = cal.slack(max_pages, DAY, 8 * RAM / 4);
        assert!(bits <= min && once <= four);
        json!({"minimum_fill_pct":fill,"max_pages":max_pages,"min_route_bytes":bits.div_ceil(8),
            "single_repeats":once,"four_repeats":four})
    });
    let rows = [1, 4].map(|copies| {
        let bits = 8 * RAM / copies;
        json!({"copies":copies,"bits_per_copy":bits,"bits_per_key_milli":bits*1000/cal.n,
            "free_set":demand(&cal,bits,DAY,false),
            "with_occupancy":demand(&cal,bits,DAY,true),
            "no_wait":demand(&cal,bits,0,false)})
    });
    json!({"days":days,"per_day":cal.daily,"members":cal.n,"unpriced_daily_remainder":DAY-cal.daily,
        "front":DAY,"slack":slack,
        "min_static_bits":cal.occupancy_bits,"one_write_min_route_bytes":min.div_ceil(8),
        "with_occupancy_one_write_min_route_bytes":(min+cal.occupancy_bits).div_ceil(8),"cases":rows})
}

#[test]
fn arbitrary_grouping_cannot_hide_age_for_free() {
    let full_days = |pb: u128| 1801 * (pb * 1_000_000_000 - 8_640_000) / DAY;
    let rows = [7, 30, 90, full_days(2), 365, full_days(10), 4096, 16384].map(horizon);
    let two = &rows[3];
    assert_eq!(two["days"], 230);
    assert_eq!(two["one_write_min_route_bytes"], 2_450_511_045_471u64);
    assert!(two["slack"][3]["min_route_bytes"].as_u64().unwrap() > RAM as u64);
    assert_eq!(
        two["cases"][0]["free_set"]["minimum_rewritten"],
        291_505_782_749u64
    );
    assert_eq!(
        two["cases"][1]["free_set"]["minimum_rewritten"],
        1_837_872_651_670u64
    );
    println!(
        "\nQOREDB_YOUNGEST {}",
        json!({"schema":"qoredb-goals/youngest/v1",
        "protocol_sha256":sha256_hex(PLAN),"shoal_protocol_sha256":sha256_hex(SHARD),
        "synthetic":true,"hardware_timing":false,"promotion":false,"qualification_evidence":false,
        "deployment_authorized":false,"finite":finite::verify(),"ram":RAM,"horizons":rows})
    );
}
