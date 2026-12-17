use super::model::{self, Kind, Placement};
use super::plan;
use super::routing;
use super::screens;
use super::{FRONTIER_PLAN, Input, grid};
use qoredb_goals::order::wave::Shape;
use serde_json::Value;

fn sample_inputs() -> [Input; 4] {
    [
        Input {
            shape: Shape::Open,
            useful: 45_312,
            bytes: 73_728,
            hits: 2_400,
            pages: 3_568,
        },
        Input {
            shape: Shape::Guarded,
            useful: 33_984,
            bytes: 65_536,
            hits: 1_872,
            pages: 2_880,
        },
        Input {
            shape: Shape::Reply,
            useful: 45_312,
            bytes: 73_728,
            hits: 2_400,
            pages: 3_568,
        },
        Input {
            shape: Shape::Abandon,
            useful: 15_104,
            bytes: 24_576,
            hits: 288,
            pages: 416,
        },
    ]
}

fn find_row<'a>(
    value: &'a Value,
    shape: &str,
    pb: u64,
    kind: &str,
    k: u64,
    n: u64,
    payload: u64,
) -> &'a Value {
    value["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| {
            row["shape"] == shape
                && row["pb"] == pb
                && row["placement"]["kind"] == kind
                && row["placement"]["k"] == k
                && row["placement"]["n"] == n
                && row["point"]["payload_bytes"] == payload
        })
        .unwrap()
}

#[test]
fn frozen_constants_and_archive_rates_are_pinned() {
    let p = plan::load(FRONTIER_PLAN).unwrap();
    assert_eq!(plan::SIZES, [2, 10]);
    assert!(plan::load(&FRONTIER_PLAN[1..]).is_err());
    assert_eq!(p.payload_bps, 100_000_000);
    assert_eq!(p.reserve_pct, 20);
    assert_eq!(p.probe_ns, 32_000);
    assert_eq!(model::borrow_rate(&p).unwrap(), 19_309_455);
    assert_eq!(plan::guarded(1_048_576).unwrap(), 1_064_960);
    assert_eq!(plan::guarded(64_000_000).unwrap(), 65_000_000);
    assert_eq!(plan::cold_guard(4096).unwrap(), 4177);
    assert_eq!(routing::slow_fraction(8, 2).unwrap(), (6, 42));
    assert_eq!(screens::shape_budget(Shape::Open), 120_832);
    assert_eq!(screens::shape_budget(Shape::Guarded), 75_520);

    let input = sample_inputs()[0];
    let private = Placement {
        kind: Kind::Private,
        n: 3,
        k: 1,
    };
    let base = model::Base::compute(&input, &p, private, 2).unwrap();
    assert_eq!(base.b, 162_711_865);
    assert_eq!(base.d, 191_060_868);
    assert_eq!(base.fragment_bytes, 73_728);
    assert_eq!(
        base.cold_share_rate,
        plan::cold_guard(base.fragment_rate + base.borrow_share).unwrap()
    );
    assert_eq!(base.cold_data_rate, 3 * base.cold_share_rate);
    assert_eq!(base.cold_root_rate, 3 * base.root_copy);

    assert_eq!(Placement::all().len(), 43);
}

#[test]
fn point_workload_and_sensitivities_pin_factor_and_routes() {
    let p = plan::load(FRONTIER_PLAN).unwrap();
    let input = sample_inputs()[0];
    let pl = Placement {
        kind: Kind::Shared,
        n: 4,
        k: 2,
    };
    let unit = Input {
        hits: 1,
        pages: 1,
        ..input
    };
    let rates = routing::point_rates(&unit, &p, pl, 4096).unwrap();
    assert_eq!(rates.q, 48_829);
    let one_body = rates.q * 4160 * 6 / 4;
    assert_eq!(rates.ideal_one_body, one_body);
    assert_eq!(rates.zero_map_root, one_body);
    assert_eq!(rates.actual, one_body + rates.q * 4 * 4160);
}

#[test]
fn spreading_the_inventory_cannot_discount_the_first_450_gb() {
    let p = plan::load(FRONTIER_PLAN).unwrap();
    for pl in Placement::all() {
        let mut base = model::Base::compute(&sample_inputs()[0], &p, pl, 2).unwrap();
        let old = routing::repair(&base, pl).unwrap();
        let prior = old.writes + base.hot_repair;
        base.reserve_first_unit().unwrap();
        let new = routing::repair(&base, pl).unwrap();
        let rate = new.writes + base.hot_repair;
        assert!(rate >= 500_000_000 && rate <= prior.max(500_000_001));
        assert_eq!(rate == prior, prior >= 500_000_000);
        assert_eq!(new.readback, new.writes);
        assert!(new.ingress >= old.ingress);
        assert!(new.target >= old.target);
        if pl.n == 128 {
            assert!(new.ingress > old.ingress);
            assert!(new.target > old.target);
        }
    }
}

#[test]
fn row_grid_and_timing_budgets_are_exact() {
    let inputs = sample_inputs();
    let value = grid(&inputs, 76_000).unwrap();
    assert_eq!(value["hardware_qualified"], false);
    assert_eq!(value["rows"].as_array().unwrap().len(), 688);
    let open = find_row(&value, "Open", 2, "Private", 1, 3, 4096);
    assert_eq!(open["timing"]["budget_ns"], 120_832);
    assert_eq!(open["timing"]["device_fits"], true);
    assert_eq!(open["timing"]["probe_fits"], true);
    let guarded = find_row(&value, "Guarded", 2, "Shared", 2, 4, 472);
    assert_eq!(guarded["timing"]["budget_ns"], 75_520);
    assert_eq!(guarded["timing"]["device_fits"], false);
    assert_eq!(guarded["timing"]["probe_fits"], true);
    let screens = open["screens"]["resources"].as_object().unwrap();
    for name in [
        "pool",
        "source",
        "fast_link",
        "slow_link",
        "ingress",
        "target",
    ] {
        let row = &screens[name];
        assert!(row["demand_bps"].as_u64().is_some());
        assert!(row["capacity_bps"].as_u64().unwrap() > 0);
        assert!(row["ratio_ppm"].as_u64().is_some());
    }
    assert!(
        open["screens"]["min_common_provision_ppm"]
            .as_u64()
            .unwrap()
            > 0
    );
}

#[test]
fn resource_coverage_worsens_with_pages_and_improves_with_site_distribution() {
    let inputs = sample_inputs();
    let base = grid(&inputs, 1_000).unwrap();
    let n_sites = [4u64, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128];
    let mut previous = u64::MAX;
    for n in n_sites {
        let row = find_row(&base, "Open", 2, "Shared", 2, n, 4096);
        let ppm = row["screens"]["min_common_provision_ppm"].as_u64().unwrap();
        assert!(ppm <= previous, "more balanced sites must not cost more");
        previous = ppm;
    }
    let mut more = inputs;
    more[0].pages *= 2;
    let worse = grid(&more, 1_000).unwrap();
    let a = find_row(&base, "Open", 2, "Private", 1, 3, 4096);
    let b = find_row(&worse, "Open", 2, "Private", 1, 3, 4096);
    assert!(
        b["screens"]["min_common_provision_ppm"].as_u64().unwrap()
            >= a["screens"]["min_common_provision_ppm"].as_u64().unwrap()
    );
    assert!(
        b["screens"]["resources"]["pool"]["demand_bps"]
            .as_u64()
            .unwrap()
            > a["screens"]["resources"]["pool"]["demand_bps"]
                .as_u64()
                .unwrap()
    );
    assert_eq!(
        b["sensitivities"]["zero_cost_map_root_leaving_data"]["point_demand_bps"].as_u64(),
        b["costs"]["point_zero_cost_map_root_bps"].as_u64()
    );
}

#[test]
fn slow_helper_probability_matches_independent_permutation_enumeration() {
    for n in 4u64..=6 {
        for k in 1..=n - 2 {
            let (numerator, denominator) = routing::slow_fraction(n as u128, k as u128).unwrap();
            let mut used = 0u64;
            let mut total = 0u64;
            for lost in 0..n {
                let others: Vec<u64> = (0..n).filter(|&site| site != lost).collect();
                let choices = 1u32 << others.len();
                for mask in 0..choices {
                    if u64::from(mask.count_ones()) != k + 1 {
                        continue;
                    }
                    let peers: Vec<u64> = others
                        .iter()
                        .enumerate()
                        .filter_map(|(i, &site)| ((mask >> i) & 1 != 0).then_some(site))
                        .collect();
                    for &withheld in &others {
                        for &slow in &others {
                            if slow == withheld {
                                continue;
                            }
                            total += 1;
                            if peers.contains(&withheld) && peers.contains(&slow) {
                                used += 1;
                            }
                        }
                    }
                }
            }
            assert_eq!(
                u128::from(used) * denominator,
                u128::from(total) * numerator,
                "n={n} k={k}"
            );
        }
    }
}

#[test]
fn malformed_inputs_and_overflow_are_rejected() {
    let inputs = sample_inputs();
    let mut bad_bytes = inputs;
    bad_bytes[0].bytes = 4097;
    assert!(grid(&bad_bytes, 1_000).is_err());
    let mut duplicate = inputs;
    duplicate[1].shape = Shape::Open;
    assert!(grid(&duplicate, 1_000).is_err());
    let mut zero_hits = inputs;
    zero_hits[0].hits = 0;
    assert!(grid(&zero_hits, 1_000).is_err());
    let mut huge = inputs;
    huge[0].useful = 1;
    huge[0].bytes = u64::MAX / 4096 * 4096;
    assert!(grid(&huge, 1_000).is_err());
}
