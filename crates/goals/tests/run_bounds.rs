//! Joint, necessary information and service screens for one domain.
#[path = "page_colours/bound.rs"]
mod bound;
#[path = "run_bounds/count.rs"]
mod count;
#[path = "folio_pilot/logs.rs"]
mod logs;
#[path = "run_bounds/service.rs"]
mod service;

use count::{PER_DAY, RAM, Shape};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};

const PLAN: &[u8] = include_bytes!("../../../docs/research/run-labels-protocol.md");
const OTHER: &[u8] = include_bytes!("../../../docs/research/page-colours-protocol.md");
const GROWTH: &[u8] = include_bytes!("../../../docs/research/rollover-protocol.md");
const STRESS: &[u8] = include_bytes!("../../../docs/research/run-labels-stress.md");

fn limits(shape: Shape) -> Value {
    let mut cases = vec![];
    for copies in [1, 4] {
        let k = shape.min_candidates(copies);
        let bytes = |width| shape.floor(width, 0).div_ceil(8) * copies;
        cases.push(json!({"copies":copies,"one_bytes":bytes(1),
            "two_bytes":bytes(2),"min_candidates_not_excluded":k,
            "min_movement_ppm_for_two":shape.min_moved(2,copies),
            "ten_percent_moved_two_bytes":shape.floor(2,shape.total()/10).div_ceil(8)*copies,
            "half_moved_two_bytes":shape.floor(2,shape.total()/2).div_ceil(8)*copies}));
    }
    json!({"receipts":shape.total(),"runs":shape.runs(),"cases":cases})
}

fn combine(shape: Shape, versions: u64) -> Value {
    let mut rows = vec![];
    for d in [6, 7, 12, 24, 96, 384, 1536] {
        let bits = bound::bits_per_key(d, 6) * (versions / d);
        let mut choices = vec![];
        for k in [1, 2] {
            // Fix the two sets of names independently. The number of
            // assignments compatible with any one advice string is at
            // most the product, even when it encodes both routes jointly.
            let total = bits + shape.floor(k, 0);
            let bytes = total.div_ceil(8);
            choices.push(json!({"candidates":k,"min_bytes":bytes,
                "excluded_one":bytes>RAM,"excluded_four":bytes*4>RAM}));
        }
        rows.push(json!({"depth":d,"complete_keys":versions/d,
            "temporal_bits":bits,"combined":choices}));
    }
    Value::Array(rows)
}

// This is not a requalification at a larger size. It locates the
// first failed day under a fixed uniform route/working-set promise.
fn horizon(copies: u64, k: u64) -> Value {
    let size = |d| Shape { count: d, other: 0 }.floor(k, 0) * copies;
    let d = (1..=10_000).find(|&d| size(d) > RAM * 8).unwrap();
    assert!(size(d - 1) <= RAM * 8);
    json!({"copies":copies,"candidates":k,"first_excluded_full_day":d,
        "prior_floor_bytes":size(d-1).div_ceil(8),"failed_floor_bytes":size(d).div_ceil(8)})
}

#[test]
fn price_labels_without_free_history() {
    let finite = count::finite();
    let mut rows = vec![];
    for pb in [2, 10] {
        let f = pb * 1_000_000_000 - 8_640_000;
        let n = 1801 * f;
        let daily = Shape::daily(n);
        let recent = Shape {
            count: 7,
            other: n - 7 * PER_DAY,
        };
        let single = Shape { count: 0, other: n };
        assert_eq!((daily.total(), recent.total(), single.total()), (n, n, n));
        assert_eq!(daily.floor(daily.runs(), 0), 0);
        assert_eq!(single.floor(1, 0), 0);
        assert!(daily.floor(1, 0) > daily.floor(2, 0));
        assert!(daily.floor(2, 0) > RAM * 8);
        let priced = service::screen(pb, daily);
        rows.push(
            json!({"pb":pb,"daily":limits(daily),"base_plus_week":limits(recent),
            "single_rewritten":limits(single),"integrated_daily":combine(daily,901*f),
            "integrated_base_week":combine(recent,901*f),"service":priced}),
        );
    }
    let mut ends = vec![];
    for copies in [1, 4] {
        for k in [1, 2] {
            ends.push(horizon(copies, k));
        }
    }
    let scaling = [16, 64, 256, 1024, 4096, 16384, 65536].map(|count| {
        let days = Shape { count, other: 0 };
        let n = days.total();
        json!({"full_runs":count,"two_bits_per_member_milli":days.floor(2,0)*1000/n,
            "half_moved_milli":days.floor(2,n/2)*1000/n})
    });
    println!(
        "\nQOREDB_RUN_BOUNDS {}",
        json!({
            "schema":"qoredb-goals/run-bounds/v1","protocol_sha256":sha256_hex(PLAN),
            "temporal_protocol_sha256":sha256_hex(OTHER),"growth_protocol_sha256":sha256_hex(GROWTH),
            "synthetic":true,"hardware_timing":false,"promotion":false,"qualification_evidence":false,
            "deployment_authorized":false,"finite":finite,"resident_budget":RAM,"per_day":PER_DAY,
            "stress_protocol_sha256":sha256_hex(STRESS),
            "rows":rows,"fixed_ram_horizon":ends,"scaling":scaling,
            "packed_growth":service::horizon()
        })
    );
}
