use qoredb::{SearchSelector, Selector, Store, Transaction};
use serde::Serialize;

use super::check::{WorkSample, store_options};
use super::format::*;
use super::model::Model;
use super::oracle;
use super::query::QueryOptions;

pub const SELECTIVE_LIMIT: u64 = 8;
pub const SELECTIVE_SMALL: u64 = 2;
pub const DENSE_ROWS: usize = 8;
pub const DENSE_LIMIT: u64 = 10_000;
pub const DENSE_SMALL: u64 = 8;
pub const ADV_ROWS: usize = 8;
pub const ADV_LIMIT: u64 = 10_000;
pub const ADV_SMALL: u64 = 8;
pub const FALLBACK_SMALL: u64 = 3;

#[derive(Clone, Debug, Default, Serialize)]
pub struct WorkStats {
    pub selective: WorkSample,
    pub selective_hits: usize,
    pub selective_small_refused: bool,
    pub selective_small: WorkSample,
    pub selective_index_examined: u64,
    pub selective_scan_examined: u64,
    pub dense: WorkSample,
    pub dense_hits: usize,
    pub dense_small_refused: bool,
    pub dense_small: WorkSample,
    pub dense_index_examined: u64,
    pub dense_scan_examined: u64,
    pub dense_control: WorkSample,
    pub dense_control_equal: bool,
    pub adversarial: WorkSample,
    pub adversarial_hits: usize,
    pub adversarial_small_refused: bool,
    pub adversarial_small: WorkSample,
    pub adversarial_index_examined: u64,
    pub adversarial_scan_examined: u64,
    pub adversarial_control: WorkSample,
    pub adversarial_control_equal: bool,
    pub fallback: WorkSample,
    pub fallback_hits: usize,
    pub fallback_small_refused: bool,
    pub fallback_small: WorkSample,
    pub fallback_index_examined: u64,
    pub fallback_scan_examined: u64,
    pub empty_group_probe: WorkSample,
    pub empty_group_probe_hits: usize,
}

pub fn verify_work(
    model: &Model,
    full: &Store,
    uncovered: &Store,
    transactions: &[Transaction],
) -> WorkStats {
    let latest = SearchSelector::One(Selector::Latest);
    let cut = full.pin(Some(65)).unwrap();
    let mut out = WorkStats::default();
    let options = QueryOptions {
        selector: latest,
        rows: 20,
        examined: SELECTIVE_LIMIT,
        after: None,
        policy: Policy::open(),
    };
    let page = model.query(cut, "zephyr", &options).unwrap();
    out.selective = WorkSample::from_page(&page, 20);
    out.selective_hits = page.items.len();
    let index = full
        .search(cut, "zephyr", &store_options(latest, 20, false))
        .unwrap();
    let scan = uncovered
        .search(cut, "zephyr", &store_options(latest, 20, true))
        .unwrap();
    out.selective_index_examined = index.examined as u64;
    out.selective_scan_examined = scan.examined as u64;

    let (small, small_stats) = model.query_measured(
        cut,
        "zephyr",
        &QueryOptions {
            examined: SELECTIVE_SMALL,
            ..options.clone()
        },
    );
    out.selective_small_refused = matches!(small, Err(Refusal::Limit));
    assert!(out.selective_small_refused);
    out.selective_small = WorkSample::from_stats(&small_stats, 0, false, 20);

    let dense_options = QueryOptions {
        selector: latest,
        rows: DENSE_ROWS,
        examined: DENSE_LIMIT,
        after: None,
        policy: Policy::open(),
    };
    let dense = model.query(cut, "red", &dense_options).unwrap();
    out.dense = WorkSample::from_page(&dense, DENSE_ROWS);
    out.dense_hits = oracle::rerank(transactions, 65, "red", latest, &Policy::open())
        .unwrap()
        .items
        .len();
    assert_eq!(out.dense.members_parsed, DENSE_ROWS as u64);
    assert!((out.dense.members_parsed as usize) < out.dense_hits);
    let index = full
        .search(cut, "red", &store_options(latest, DENSE_ROWS, false))
        .unwrap();
    let scan = uncovered
        .search(cut, "red", &store_options(latest, DENSE_ROWS, true))
        .unwrap();
    out.dense_index_examined = index.examined as u64;
    out.dense_scan_examined = scan.examined as u64;

    let (small, small_stats) = model.query_measured(
        cut,
        "red",
        &QueryOptions {
            examined: DENSE_SMALL,
            ..dense_options.clone()
        },
    );
    assert!(matches!(small, Err(Refusal::Limit)));
    out.dense_small_refused = true;
    out.dense_small = WorkSample::from_stats(&small_stats, 0, false, DENSE_ROWS);

    let (control, control_stats) = model.query_full_enum(cut, "red", &dense_options);
    let control = control.unwrap();
    out.dense_control_equal = control.items == dense.items;
    assert!(out.dense_control_equal);
    out.dense_control = WorkSample::from_stats(
        &control_stats,
        control.items.len(),
        control.next.is_some(),
        DENSE_ROWS,
    );
    assert_eq!(out.dense_control.members_parsed as usize, out.dense_hits);

    let adv_options = QueryOptions {
        selector: latest,
        rows: ADV_ROWS,
        examined: ADV_LIMIT,
        after: None,
        policy: Policy::open(),
    };
    let adv = model.query(cut, "adv", &adv_options).unwrap();
    out.adversarial = WorkSample::from_page(&adv, ADV_ROWS);
    out.adversarial_hits = oracle::rerank(transactions, 65, "adv", latest, &Policy::open())
        .unwrap()
        .items
        .len();
    assert_eq!(out.adversarial.members_parsed, ADV_ROWS as u64);
    let index = full
        .search(cut, "adv", &store_options(latest, ADV_ROWS, false))
        .unwrap();
    let scan = uncovered
        .search(cut, "adv", &store_options(latest, ADV_ROWS, true))
        .unwrap();
    out.adversarial_index_examined = index.examined as u64;
    out.adversarial_scan_examined = scan.examined as u64;
    assert!(out.adversarial.examined > out.dense.examined);
    let (small, small_stats) = model.query_measured(
        cut,
        "adv",
        &QueryOptions {
            examined: ADV_SMALL,
            ..adv_options.clone()
        },
    );
    assert!(matches!(small, Err(Refusal::Limit)));
    out.adversarial_small_refused = true;
    out.adversarial_small = WorkSample::from_stats(&small_stats, 0, false, ADV_ROWS);
    let (control, control_stats) = model.query_full_enum(cut, "adv", &adv_options);
    let control = control.unwrap();
    out.adversarial_control_equal = control.items == adv.items;
    assert!(out.adversarial_control_equal);
    out.adversarial_control = WorkSample::from_stats(
        &control_stats,
        control.items.len(),
        control.next.is_some(),
        ADV_ROWS,
    );
    assert_eq!(
        out.adversarial_control.members_parsed as usize,
        out.adversarial_hits
    );

    let fallback_options = QueryOptions {
        selector: latest,
        rows: 20,
        examined: 100_000,
        after: None,
        policy: Policy::open(),
    };
    let fallback = model.query(cut, "alpha beta", &fallback_options).unwrap();
    out.fallback = WorkSample::from_page(&fallback, 20);
    out.fallback_hits = fallback.items.len();
    assert!(out.fallback.fallback);
    let index = full
        .search(cut, "alpha beta", &store_options(latest, 20, false))
        .unwrap();
    let scan = uncovered
        .search(cut, "alpha beta", &store_options(latest, 20, true))
        .unwrap();
    out.fallback_index_examined = index.examined as u64;
    out.fallback_scan_examined = scan.examined as u64;
    let (small, small_stats) = model.query_measured(
        cut,
        "alpha beta",
        &QueryOptions {
            examined: FALLBACK_SMALL,
            ..fallback_options.clone()
        },
    );
    assert!(matches!(small, Err(Refusal::Limit)));
    assert!(small_stats.bytes_read > 0);
    out.fallback_small_refused = true;
    out.fallback_small = WorkSample::from_stats(&small_stats, 0, false, 20);
    let empty_options = QueryOptions {
        selector: latest,
        rows: 20,
        examined: SELECTIVE_LIMIT,
        after: None,
        policy: Policy::open(),
    };
    let empty = model.query(cut, "alpha", &empty_options).unwrap();
    assert!(empty.work.empty_groups > 0);
    out.empty_group_probe = WorkSample::from_page(&empty, 20);
    out.empty_group_probe_hits = empty.items.len();
    out
}
