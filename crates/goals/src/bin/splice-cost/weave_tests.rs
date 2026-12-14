use super::*;
use crate::{Calendar, Input};

fn sample(layout: &str, runs: u128) -> (u128, u128, u128) {
    let events = 576 * runs + 432;
    let key = match layout {
        "Ticks" => 4 * events,
        "Marks" => 2 * (runs + 1) + 4 * events,
        "Order" => 8 * events,
        _ => 4 * events,
    };
    let pages = key.div_ceil(4096).max(1);
    let work = match layout {
        "Ticks" | "Marks" => 36 * (runs + 1),
        "Order" => 8 * (u128::from(events.ilog2()) * 2 + 8),
        _ => 8 * (u128::from(events.ilog2()) + 4),
    };
    let cold = match layout {
        "Order" | "Pruned" => (work / 8 / 16).max(1).min(pages),
        _ => (work.div_ceil(4096)).max(1).min(pages),
    };
    (key, work.max(1), cold)
}

fn row(shape: &str, layout: &str, runs: u128) -> DepthRow {
    let (key, work, cold) = sample(layout, runs);
    let pages = key.div_ceil(4096).max(1);
    let prefix = (1..=runs)
        .map(|r| sample(layout, r).0.div_ceil(4096).max(1))
        .sum();
    let (old_pages, old_bytes) = if runs == 1 {
        (0, 0)
    } else {
        let (key, _, _) = sample(layout, runs - 1);
        (key.div_ceil(4096).max(1), key)
    };
    DepthRow {
        shape: shape.into(),
        layout: layout.into(),
        runs,
        pages,
        key_bytes: key,
        work,
        cold,
        prefix_pages: prefix,
        old_pages,
        old_bytes,
        witness: None,
        builder: None,
        index_sha256: None,
        pointers_sha256: None,
    }
}

fn full() -> Vec<DepthRow> {
    let mut out = vec![];
    for shape in SHAPES {
        for layout in LAYOUTS {
            out.extend(RUNS.into_iter().map(|r| row(shape, layout, r)));
        }
    }
    out
}

fn prior() -> Previous {
    let allocated = 25 * 5120;
    Previous {
        pb: 2,
        slow: 100,
        replace: false,
        churn: false,
        pack: Pack {
            unit: 512,
            isolated: false,
            data_width: 5120,
            locator_width: 4608,
            data_records: 25,
            locator_records: 0,
            allocated,
            units: (allocated * 4096).div_ceil(4160) + 576,
            tickets: 0,
            metadata_bytes: 512,
            locator_accesses: 0,
            max_accesses: 0,
            read_increment: query(5120) - BASE_Q,
            memory_bps: 6_250_000,
        },
    }
}

fn calendars() -> crate::Grid {
    let mut grid = crate::Grid::new();
    for i in 0..48 {
        grid.insert(
            (2, 100, i),
            Input {
                calendar: Calendar {
                    id: i,
                    pb: 2,
                    history_bytes: 2_000_000_000_000_000,
                    growth: 1_000_000_000,
                    reads_bps: 1_000_000_000,
                    writes_bps: 1_000_000_000,
                    audit_bps: 0,
                    repair_bps: 0,
                    probe: false,
                },
                bulk: 1,
            },
        );
    }
    grid
}

#[test]
fn grid_accepts_the_measured_depth() {
    let rows = full();
    assert_eq!(rows.len(), 128);
    let depths = grid(&rows).unwrap();
    assert_eq!(depths.len(), 16);
    assert!(depths.values().all(|v| v.len() == 8));
    assert_eq!(
        depths[&("Corrections".into(), "Ticks".into())][0].old_pages,
        0
    );
}

#[test]
fn grid_rejects_broken_depth() {
    let mut rows = full();
    rows[1] = rows[0].clone();
    assert!(grid(&rows).is_err());

    let mut rows = full();
    rows[1].prefix_pages = rows[1].old_pages;
    assert!(grid(&rows).is_err());

    let mut rows = full();
    rows[1].old_pages += 1;
    assert!(grid(&rows).is_err());

    let mut rows = full();
    rows[2].cold = rows[2].pages + 1;
    assert!(grid(&rows).is_err());

    let mut rows = full();
    rows.pop();
    assert!(grid(&rows).is_err());
}

#[test]
fn head_and_prefix_match_the_contract() {
    let d = row("Corrections", "Ticks", 4);
    let offline = price::inventory(&d, false, false);
    assert_eq!(offline.build_h, price::head(4, d.pages));
    assert_eq!(offline.aux_pages, 20 + d.pages);
    assert_eq!(offline.feed_pages, 20);
    let online = price::inventory(&d, true, false);
    assert_eq!(
        online.prefix_h,
        128 * 10 + 1024 * 4 + 32 * (50 + d.prefix_pages)
    );
    assert_eq!(online.feed_pages, 50);
    assert_eq!(online.aux_pages, 50 + d.prefix_pages);
    assert_eq!(online.prefix_runs, 10);
    let churn = price::inventory(&d, true, true);
    assert_eq!(churn.build_h, price::head(4, d.pages));
    assert_eq!(churn.feed_pages, 20);
}

#[test]
fn staged_pages_are_written_many_times_but_retained_twice() {
    let d = row("Corrections", "Order", 4);
    let g = calendars();
    let p = prior();
    let a = price::group(&d, &p, &g, true).unwrap();
    let b = price::group(&d, &Previous { churn: true, ..p }, &g, true).unwrap();
    let c = &a["directory"];
    let h = price::head(4, d.pages) + price::head(3, d.old_pages);
    let stored = (20 + d.pages + d.old_pages) * 4608;
    assert_eq!(
        c["resident_group"],
        json!(h + 256 + d.key_bytes + d.old_bytes)
    );
    assert_eq!(c["cold_extra"], json!(h + (stored * 4096).div_ceil(4160)));
    assert_eq!(b["directory"]["cold_extra"], c["cold_extra"]);
    assert_eq!(
        c["build_bytes"],
        json!(price::inventory(&d, true, false).prefix_h + (50 + d.prefix_pages) * 4608)
    );
    assert_eq!(
        b["directory"]["build_bytes"],
        json!(price::head(4, d.pages) + (20 + d.pages) * 4608)
    );
    let at = c["lookup"].as_u64().unwrap() as u128;
    assert_eq!(
        c["line_memory"],
        json!(((at + 7 * d.work) * QUERY).div_ceil(4096))
    );
}

#[test]
fn ppm_bound_is_tight_on_both_sides() {
    let one = 1_000_000u128;
    assert_eq!(price::ppm_limit(one, |_| false), None);
    assert_eq!(price::ppm_limit(one, |p| p <= 123_456), Some(123_456));
    assert_eq!(price::ppm_limit(one, |_| true), Some(one));
    assert_eq!(price::ppm_limit(one, |p| p == 0), Some(0));
}

#[test]
fn row_exposes_six_monotone_masks() {
    let d = row("Corrections", "Ticks", 4);
    let out = price::group(&d, &prior(), &calendars(), false).unwrap();
    assert_eq!(
        out["directory"]["groups"],
        json!((2u128 * 10_000_000_000u128).div_ceil(576 * 4))
    );
    assert_eq!(out["ceilings"].as_array().unwrap().len(), 48);
    for (key, value) in out["pass"].as_array().unwrap().iter().enumerate() {
        let mask = out["masks"][key].as_u64().unwrap();
        assert_eq!(mask.count_ones(), value.as_u64().unwrap() as u32);
    }
    let mask = |i: usize| out["masks"][i].as_u64().unwrap();
    assert_eq!(mask(1) & !mask(0), 0);
    assert_eq!(mask(2) & !mask(1), 0);
    assert_eq!(mask(3) & !mask(2), 0);
    assert_eq!(mask(4) & !mask(0), 0);
    assert_eq!(mask(5), mask(0));
    assert_eq!(out["billing_sha256"].as_str().unwrap().len(), 64);
}
