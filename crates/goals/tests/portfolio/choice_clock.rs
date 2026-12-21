use super::{OnceLock, Value, inputs};
use qoredb_goals::convergence::causal::portfolio::inventory;
use qoredb_goals::tournament::obligations::{FRESH, explain};

#[path = "choice_clock/oracle.rs"]
mod oracle;
use oracle::*;

const ROUTES: [&str; 8] = [
    "direct",
    "menu_hit",
    "menu_miss",
    "stripe_all",
    "stripe_pair",
    "stripe_one",
    "replica_pair",
    "stripe_blackout",
];

fn prices() -> &'static [Value] {
    static CACHE: OnceLock<Value> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            let input = inputs();
            qoredb_goals::tournament::choice::prices(&input.layout, &input.priced).unwrap()
        })
        .as_array()
        .unwrap()
}

#[test]
fn d075_calibration_and_route_surface() {
    let input = inputs();
    let rows = inventory::rows(&input.layout, &input.priced).unwrap();
    assert_eq!(rows.len(), 112);
    let g100 = g100_rows(&rows).collect::<Vec<_>>();
    assert_eq!(g100.len(), 56);
    for &row in &g100 {
        for seal in [0u8, 1] {
            let code = [seal, 0, 0, 1, 2, 2, 4, 4];
            let got = explain(FRESH[0], code, row, SERVICE, 2, true).unwrap();
            let (elapsed, cpu) = row_clock(row, 0, seal);
            assert_eq!(got["elapsed_ns"].as_u64(), u64::try_from(elapsed).ok());
            assert_eq!(got["cpu_ns"].as_u64(), u64::try_from(cpu).ok());
        }
    }
    let entries = prices();
    assert_eq!(entries.len(), 8);
    for (index, entry) in entries.iter().enumerate() {
        assert_eq!(entry["name"].as_str(), Some(ROUTES[index]));
    }
    let direct = &entries[0];
    assert_eq!(direct["stage_max_bytes"], 0);
    assert_eq!(direct["hot_bytes"], 62_464);
    assert_eq!(direct["extra_wire"], 1_024);
    assert_eq!(
        direct["cold"],
        inventory::calendars(&input.priced, 1_024).unwrap()
    );
    let ceilings = direct["ceilings"].as_array().unwrap();
    assert_eq!(ceilings.len(), 2);
    let outcome = ceilings.iter().find(|c| c["seal"] == 0).unwrap();
    let inputs_seal = ceilings.iter().find(|c| c["seal"] == 1).unwrap();
    assert_eq!(outcome["margin_ns"].as_i64(), Some(2_894));
    assert_eq!(outcome["limit_ns"].as_i64(), Some(18_894));
    assert!(outcome["reply_ns"].as_i64().is_some_and(|v| v >= 18_894));
    assert_eq!(inputs_seal["margin_ns"].as_i64(), Some(1_817));
    assert_eq!(inputs_seal["limit_ns"].as_i64(), Some(17_817));
    assert!(
        inputs_seal["reply_ns"]
            .as_i64()
            .is_some_and(|v| v >= 17_817)
    );
    assert_eq!(outcome["fits"], true);
    assert_eq!(inputs_seal["fits"], true);
}

#[test]
fn prices_match_independent_clock_for_every_route_and_seal() {
    let input = inputs();
    let rows = inventory::rows(&input.layout, &input.priced).unwrap();
    let expected = expected_prices(&rows, &input.priced);
    let entries = prices();
    assert_eq!(entries.len(), expected.len());
    for (index, (entry, want)) in entries.iter().zip(&expected).enumerate() {
        let name = ROUTES[index];
        assert_eq!(entry["name"].as_str(), Some(name));
        assert_eq!(
            entry["stage_max_bytes"].as_u64(),
            Some(want.stage_max_bytes),
            "{name}"
        );
        assert_eq!(entry["hot_bytes"].as_u64(), Some(want.hot_bytes), "{name}");
        assert_eq!(
            entry["extra_wire"].as_u64(),
            Some(want.extra_wire),
            "{name}"
        );
        assert_eq!(entry["cold"], want.cold, "{name} top-level cold");
        let ceilings = entry["ceilings"].as_array().unwrap();
        assert_eq!(ceilings.len(), 2, "{name}");
        for want_ceiling in &want.ceilings {
            let ceiling = ceilings
                .iter()
                .find(|c| c["seal"].as_u64() == Some(want_ceiling.seal))
                .unwrap_or_else(|| panic!("{name} missing seal {}", want_ceiling.seal));
            let tag = format!("{name} seal={}", want_ceiling.seal);
            assert_eq!(
                ceiling["limit_ns"].as_i64(),
                Some(i64::try_from(want_ceiling.limit_ns).unwrap()),
                "{tag} limit"
            );
            assert_eq!(
                ceiling["reply_ns"].as_i64(),
                Some(i64::try_from(want_ceiling.reply_ns).unwrap()),
                "{tag} reply"
            );
            assert_eq!(
                ceiling["margin_ns"].as_i64(),
                Some(i64::try_from(want_ceiling.margin_ns).unwrap()),
                "{tag} margin"
            );
            assert_eq!(
                ceiling["fits"].as_bool(),
                Some(want_ceiling.fits),
                "{tag} fits"
            );
            assert_eq!(
                ceiling["hot_bytes"].as_u64(),
                Some(want_ceiling.hot_bytes),
                "{tag} hot"
            );
            assert_eq!(
                ceiling["extra_wire"].as_u64(),
                Some(want_ceiling.extra_wire),
                "{tag} wire"
            );
            assert_eq!(ceiling["cold"], want_ceiling.cold, "{tag} cold");
        }
    }
}

#[test]
fn per_arm_payload_wire_hot_and_deficits_are_exact() {
    let input = inputs();
    let rows = inventory::rows(&input.layout, &input.priced).unwrap();
    let entries = prices();
    let stage = [0u64, 30_464, 30_464, 7_808, 7_808, 7_808, 15_360, 7_808];
    let extra = [
        1_024u64, 32_258, 62_464, 1_024, 2_048, 17_152, 2_048, 17_152,
    ];
    let hot = [
        62_464u64, 93_184, 93_184, 70_528, 70_528, 70_528, 78_080, 70_528,
    ];
    let mut fits_count = 0;
    for index in 0..8 {
        let entry = &entries[index];
        let name = ROUTES[index];
        assert_eq!(
            entry["stage_max_bytes"].as_u64(),
            Some(stage[index]),
            "{name}"
        );
        assert_eq!(entry["extra_wire"].as_u64(), Some(extra[index]), "{name}");
        assert_eq!(entry["hot_bytes"].as_u64(), Some(hot[index]), "{name}");
        for seal in [0u64, 1] {
            let ceiling = entry["ceilings"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["seal"].as_u64() == Some(seal))
                .unwrap();
            let add = if seal == 1 { 256 } else { 0 };
            assert_eq!(
                ceiling["extra_wire"].as_u64(),
                Some(extra[index] + add),
                "{name} seal={seal} extra_wire"
            );
            assert_eq!(
                ceiling["hot_bytes"].as_u64(),
                Some(hot[index] + add),
                "{name} seal={seal} hot_bytes"
            );
            let hot_bytes = hot[index] as i64 + add as i64;
            assert_eq!(ceiling["hot_bytes"].as_i64().unwrap(), hot_bytes);
            if hot_bytes > HOT_CAP as i64 {
                assert_eq!(ceiling["fits"], false, "{name} seal={seal} hot deficit");
            } else {
                assert_eq!(hot_bytes, HOT_CAP as i64 - 3_072 + add as i64);
            }
            if ceiling["fits"] == true {
                fits_count += 1;
            }
        }
    }
    assert_eq!(fits_count, 2, "only direct fits the hot cap and all gates");
    assert_eq!(
        hot.iter().map(|&v| v > HOT_CAP as u64).collect::<Vec<_>>(),
        vec![false, true, true, true, true, true, true, true]
    );
    // Four outcome evidence units, five for inputs. Two checked shadows in both.
    for row in &rows {
        for (index, entry) in entries.iter().enumerate() {
            let mix = route_mix(index, row.h);
            let actual = &entry["sizes"][usize::from(row.h == 20_480)];
            assert_eq!(actual["vote"].as_u64(), u64::try_from(mix.vote_body).ok());
            assert_eq!(actual["stage"].as_u64(), u64::try_from(mix.stage).ok());
            let staged = if mix.staged { 256 } else { 0 };
            assert_eq!(mix.vote_body, mix.body - mix.useful + mix.residual + staged);
            assert_eq!(mix.stage, if mix.staged { mix.payload + 256 } else { 0 });
        }
    }
}

#[test]
fn limits_are_maximal_fitting_and_first_successor_fails() {
    let input = inputs();
    let rows = inventory::rows(&input.layout, &input.priced).unwrap();
    let expected = expected_prices(&rows, &input.priced);
    let entries = prices();
    for (index, want) in expected.iter().enumerate() {
        let entry = &entries[index];
        let staged = want.stage_max_bytes > 0;
        let nominal = 16_000 * (1 + i128::from(staged));
        let reply_rows = g100_rows(&rows)
            .filter(|r| matches!(r.label.as_str(), "Reply:1" | "Reply:2"))
            .collect::<Vec<_>>();
        assert!(!reply_rows.is_empty());
        for want_ceiling in &want.ceilings {
            let mut cpu_ok = true;
            let seal = want_ceiling.seal as u8;
            let ceiling = entry["ceilings"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["seal"].as_u64() == Some(want_ceiling.seal))
                .unwrap();
            let got_limit = ceiling["limit_ns"].as_i64().unwrap() as i128;
            let got_reply = ceiling["reply_ns"].as_i64().unwrap() as i128;
            let got_margin = ceiling["margin_ns"].as_i64().unwrap() as i128;
            let got_hot = i128::from(ceiling["hot_bytes"].as_u64().unwrap());
            let got_fits = ceiling["fits"].as_bool().unwrap();
            assert_eq!(got_margin, got_limit - nominal);
            assert!(got_reply >= got_limit);
            let mut rates = Vec::new();
            for row in g100_rows(&rows) {
                let (elapsed, cpu) = row_clock(row, index, seal);
                let budget = i128::from(row.budget);
                if cpu > 4 * budget {
                    cpu_ok = false;
                }
                rates.push((
                    row,
                    elapsed,
                    (budget - elapsed).div_euclid(i128::from(row.count)),
                ));
            }
            let min_rate = rates.iter().map(|(_, _, r)| *r).min().unwrap();
            assert_eq!(got_limit - nominal, min_rate);
            assert_eq!(got_limit, want_ceiling.limit_ns);
            let reply_min = reply_rows
                .iter()
                .map(|row| {
                    let (elapsed, _) = row_clock(row, index, seal);
                    (i128::from(row.budget) - elapsed).div_euclid(i128::from(row.count))
                })
                .min()
                .unwrap();
            assert_eq!(got_reply - nominal, reply_min);
            assert_eq!(got_reply, want_ceiling.reply_ns);
            // limit_ns is the largest combined device allowance that fits every
            // g=100 row; its successor violates the binding row.
            for (row, elapsed, rate) in &rates {
                let budget = i128::from(row.budget);
                let count = i128::from(row.count);
                assert!(elapsed + *rate * count <= budget);
                if *rate == min_rate {
                    assert!(
                        elapsed + (*rate + 1) * count > budget,
                        "successor must fail"
                    );
                }
            }
            let fits =
                got_margin >= 0 && cpu_ok && got_hot <= HOT_CAP && cold_fits(&ceiling["cold"]);
            assert_eq!(got_fits, fits);
            assert_eq!(got_fits, want_ceiling.fits);
            if got_margin < 0 {
                assert!(nominal > got_limit);
            } else {
                assert!(nominal <= got_limit);
            }
        }
    }
}

#[test]
fn ceiling_rows_match_all_896_inventory_rows() {
    let input = inputs();
    let rows = inventory::rows(&input.layout, &input.priced).unwrap();
    let g100 = g100_rows(&rows).collect::<Vec<_>>();
    assert_eq!(g100.len(), 56);
    let entries = prices();
    assert_eq!(entries.len(), 8);
    let mut checked = 0usize;
    for (index, entry) in entries.iter().enumerate() {
        assert_eq!(entry["name"].as_str(), Some(ROUTES[index]));
        let ceilings = entry["ceilings"].as_array().unwrap();
        assert_eq!(ceilings.len(), 2);
        for seal in [0u8, 1] {
            let ceiling = ceilings
                .iter()
                .find(|c| c["seal"].as_u64() == Some(u64::from(seal)))
                .unwrap_or_else(|| panic!("{} missing seal {seal}", ROUTES[index]));
            let reported = ceiling["rows"]
                .as_array()
                .unwrap_or_else(|| panic!("{} seal {seal} missing rows array", ROUTES[index]));
            assert_eq!(reported.len(), g100.len());
            for (row, actual) in g100.iter().zip(reported) {
                let tag = format!(
                    "{} seal={seal} row={} pending={} late={}",
                    ROUTES[index], row.label, row.pending, row.late
                );
                let (elapsed, cpu) = row_clock(row, index, seal);
                let nominal = 16_000 * (1 + i128::from(route_mix(index, row.h).staged));
                let non_device = elapsed - i128::from(row.count) * nominal;
                let allowance =
                    (i128::from(row.budget) - non_device).div_euclid(i128::from(row.count));
                assert_eq!(
                    actual["label"].as_str(),
                    Some(row.label.as_str()),
                    "{tag} label"
                );
                assert_eq!(
                    actual["pending"].as_bool(),
                    Some(row.pending),
                    "{tag} pending"
                );
                assert_eq!(actual["late"].as_bool(), Some(row.late), "{tag} late");
                assert_eq!(actual["link"].as_u64(), Some(100), "{tag} link");
                assert_eq!(
                    actual["budget_ns"].as_u64(),
                    Some(row.budget),
                    "{tag} budget"
                );
                assert_eq!(actual["count"].as_u64(), Some(row.count), "{tag} count");
                assert_eq!(
                    actual["non_device_ns"].as_u64(),
                    u64::try_from(non_device).ok(),
                    "{tag} non_device"
                );
                assert_eq!(
                    actual["cpu_ns"].as_u64(),
                    u64::try_from(cpu).ok(),
                    "{tag} cpu"
                );
                assert_eq!(
                    actual["allowance_ns"].as_i64(),
                    Some(i64::try_from(allowance).unwrap()),
                    "{tag} allowance"
                );
                let earlier = if matches!(index, 1 | 2) {
                    let mix = route_mix(index, row.h);
                    let factor = if row.late { 10 } else { 8 };
                    1500 + (16 * mix.stage + 99) / 100 + factor * mix.stage / 32 + mix.payload / 32
                } else {
                    0
                };
                assert_eq!(
                    actual["before_choice_ns"].as_u64(),
                    u64::try_from(earlier).ok()
                );
                assert_eq!(
                    actual["post_choice_limit_ns"].as_i64(),
                    i64::try_from(allowance + earlier).ok()
                );
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 896);
    // Pinned direct outcome row: D075 calibration elapsed excludes the 16 us force.
    let direct = &entries[0]["ceilings"];
    let outcome = direct
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["seal"] == 0)
        .unwrap()["rows"]
        .as_array()
        .unwrap();
    let steady = outcome
        .iter()
        .find(|r| r["label"] == "steady:0:1000" && r["late"] == true && r["pending"] == false)
        .unwrap();
    assert_eq!(
        steady["non_device_ns"].as_u64(),
        Some(763_633_913 - 12_563 * 16_000)
    );
    assert_eq!(steady["allowance_ns"].as_i64(), Some(18_894));
    assert_eq!(steady["cpu_ns"].as_u64(), Some(696_983_432));
}

#[test]
fn cold_capacity_boundaries_and_rejections() {
    let input = inputs();
    let entries = prices();
    for (index, entry) in entries.iter().enumerate() {
        let name = ROUTES[index];
        for seal in [0u64, 1] {
            let ceiling = entry["ceilings"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["seal"].as_u64() == Some(seal))
                .unwrap();
            let extra = ceiling["extra_wire"].as_u64().unwrap();
            let expected = inventory::calendars(&input.priced, extra).unwrap();
            assert_eq!(ceiling["cold"], expected, "{name} seal={seal} cold");
            assert_eq!(ceiling["cold"]["calendars"].as_array().unwrap().len(), 7);
            assert_eq!(
                ceiling["cold"]["order"].as_u64(),
                Some(1_083_273_391 + extra * 12_563),
                "{name} seal={seal} order"
            );
            let links = ceiling["cold"]["links"].as_array().unwrap();
            assert_eq!(
                (links[0]["g"].as_u64(), links[0]["fits"].as_bool()),
                (Some(50), Some(false))
            );
            assert_eq!(
                (links[1]["g"].as_u64(), links[1]["fits"].as_bool()),
                (Some(100), Some(true))
            );
            for (link, first, kind, pct) in [
                (&links[0], None, "max_cap_failure", 300u64),
                (&links[1], Some(297u64), "preceding_failure", 296),
            ] {
                let allocations = link["allocations"].as_array().unwrap();
                assert_eq!(allocations.len(), 3);
                for (allocation, (owners, lanes)) in
                    allocations.iter().zip([(2u64, 11u64), (3, 8), (6, 4)])
                {
                    assert_eq!(allocation["owners"].as_u64(), Some(owners));
                    assert_eq!(allocation["lanes"].as_u64(), Some(lanes));
                    assert_eq!(allocation["first_pct"].as_u64(), first);
                    assert_eq!(allocation["failure"]["kind"], kind);
                    assert_eq!(allocation["failure"]["pct"].as_u64(), Some(pct));
                }
            }
        }
        assert_eq!(
            entry["cold"],
            entry["ceilings"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["seal"] == 0)
                .unwrap()["cold"]
        );
    }
    assert!(inventory::calendars(&input.priced, 65_536).is_ok());
    assert!(inventory::calendars(&input.priced, 65_537).is_err());
    let mut layout = input.layout.clone();
    layout["tamper"] = serde_json::json!(true);
    assert!(qoredb_goals::tournament::choice::prices(&layout, &input.priced).is_err());
    let mut priced = input.priced.clone();
    priced.push(b' ');
    assert!(qoredb_goals::tournament::choice::prices(&input.layout, &priced).is_err());
}
