use qoredb::{
    Cut, SearchOptions, SearchPage, SearchPath, SearchScore, SearchSelector, Selector, Store,
};
use std::collections::BTreeSet;

use super::format::*;
use super::query::{BridgePage, Composite, QueryOptions, naive_merge_lists};

pub const SELECTIVE_LIMIT: u64 = 8;
pub const SELECTIVE_SMALL: u64 = 2;
pub const DENSE_LIMIT: u64 = 8;
pub const DENSE_ADEQUATE: u64 = 10_000;

#[derive(Clone, Debug, Default)]
pub struct Counters {
    pub bridge_calls: usize,
    pub pages: usize,
    pub components: usize,
}

#[derive(Clone, Copy)]
struct PagedCase {
    sequence: u64,
    text: &'static str,
    selector: SearchSelector,
    rows: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkSample {
    pub examined: u64,
    pub postings: u64,
    pub chains: u64,
    pub docs: u64,
    pub files_read: u64,
    pub files_probed: u64,
    pub bytes: u64,
    pub total_hits: usize,
}

impl WorkSample {
    fn from_page(page: &BridgePage) -> Self {
        Self {
            examined: page.examined,
            postings: page.work.postings,
            chains: page.work.chains,
            docs: page.work.docs,
            files_read: page.work.files_read,
            files_probed: page.work.files_probed,
            bytes: page.work.bytes_read,
            total_hits: page.total_hits,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PassStats {
    pub bridge_calls: usize,
    pub pages: usize,
    pub components: usize,
    pub selective: WorkSample,
    pub selective_small_refused: bool,
    pub selective_index_examined: u64,
    pub selective_scan_examined: u64,
    pub dense: WorkSample,
    pub dense_small_refused: bool,
    pub dense_index_examined: u64,
    pub dense_scan_examined: u64,
    pub untouched_before: SearchScore,
    pub untouched_after: SearchScore,
    pub untouched_same_version: bool,
    pub stale_totals_score: SearchScore,
    pub stale_totals_differs: bool,
    pub merge_total: usize,
    pub merge_correct: usize,
    pub merge_extra: usize,
    pub suppressed_absent: bool,
    pub suppressed_all_present: bool,
    pub tie_equal: bool,
    pub tie_ordered: bool,
    pub conjunction_ok: bool,
}

pub fn verify_pass(bridge: &Composite, full: &Store, uncovered: &Store) -> PassStats {
    let latest = SearchSelector::One(Selector::Latest);
    let all = SearchSelector::All;
    let mut counters = Counters::default();
    let cuts = [2u64, 3, 4, 5, 6, 65];
    let texts = ["red", "alpha beta", "one", "zephyr", "missing"];
    for &sequence in &cuts {
        let cut = full.pin(Some(sequence)).unwrap();
        for selector in [latest, all] {
            for text in texts {
                verify_full(bridge, full, uncovered, cut, text, selector, &mut counters);
            }
        }
    }

    let paged = [
        PagedCase {
            sequence: 65,
            text: "red",
            selector: latest,
            rows: 2,
        },
        PagedCase {
            sequence: 65,
            text: "red",
            selector: all,
            rows: 3,
        },
        PagedCase {
            sequence: 3,
            text: "one",
            selector: latest,
            rows: 1,
        },
        PagedCase {
            sequence: 4,
            text: "one",
            selector: latest,
            rows: 1,
        },
        PagedCase {
            sequence: 3,
            text: "alpha beta",
            selector: latest,
            rows: 1,
        },
        PagedCase {
            sequence: 4,
            text: "alpha beta",
            selector: latest,
            rows: 1,
        },
        PagedCase {
            sequence: 65,
            text: "zephyr",
            selector: latest,
            rows: 1,
        },
        PagedCase {
            sequence: 6,
            text: "red",
            selector: latest,
            rows: 2,
        },
    ];
    for case in paged {
        let cut = full.pin(Some(case.sequence)).unwrap();
        verify_paged(bridge, full, uncovered, cut, case, &mut counters);
    }

    let cut65 = full.pin(Some(65)).unwrap();
    let selective_opts = QueryOptions {
        selector: latest,
        rows: 20,
        examined: SELECTIVE_LIMIT,
        after: None,
    };
    let selective = bridge.query(cut65, "zephyr", &selective_opts).unwrap();
    counters.bridge_calls += 1;
    let selective_terms = query_terms("zephyr").unwrap();
    verify_components(&selective, &selective_terms, &mut counters);
    let selective_index = full
        .search(cut65, "zephyr", &store_options(latest, 20))
        .unwrap();
    let selective_scan = uncovered
        .search(cut65, "zephyr", &store_options(latest, 20))
        .unwrap();
    check_page(&selective, &selective_index, SearchPath::Index);
    check_page(&selective, &selective_scan, SearchPath::Scan);
    let selective_index_examined = selective_index.examined as u64;
    let selective_scan_examined = selective_scan.examined as u64;
    let selective_small = bridge.query(
        cut65,
        "zephyr",
        &QueryOptions {
            selector: latest,
            rows: 20,
            examined: SELECTIVE_SMALL,
            after: None,
        },
    );
    let selective_small_refused = matches!(selective_small, Err(Refusal::Limit));
    assert!(selective_small_refused);

    let dense = bridge
        .query(
            cut65,
            "red",
            &QueryOptions {
                selector: latest,
                rows: 20,
                examined: DENSE_ADEQUATE,
                after: None,
            },
        )
        .unwrap();
    counters.bridge_calls += 1;
    let dense_terms = query_terms("red").unwrap();
    verify_components(&dense, &dense_terms, &mut counters);
    let dense_index = full
        .search(cut65, "red", &store_options(latest, 20))
        .unwrap();
    let dense_scan = uncovered
        .search(cut65, "red", &store_options(latest, 20))
        .unwrap();
    check_page(&dense, &dense_index, SearchPath::Index);
    check_page(&dense, &dense_scan, SearchPath::Scan);
    let dense_index_examined = dense_index.examined as u64;
    let dense_scan_examined = dense_scan.examined as u64;
    let dense_small = bridge.query(
        cut65,
        "red",
        &QueryOptions {
            selector: latest,
            rows: 20,
            examined: DENSE_LIMIT,
            after: None,
        },
    );
    let dense_small_refused = matches!(dense_small, Err(Refusal::Limit));
    assert!(dense_small_refused);

    let cut3 = full.pin(Some(3)).unwrap();
    let cut4 = full.pin(Some(4)).unwrap();
    let before = bridge
        .query(cut3, "one", &full_bridge_options(latest))
        .unwrap();
    let after = bridge
        .query(cut4, "one", &full_bridge_options(latest))
        .unwrap();
    counters.bridge_calls += 2;
    let hit_before = before
        .items
        .iter()
        .find(|hit| hit.version.entity == "m/keep")
        .unwrap();
    let hit_after = after
        .items
        .iter()
        .find(|hit| hit.version.entity == "m/keep")
        .unwrap();
    let untouched_same_version = hit_before.version.id == hit_after.version.id;
    assert!(untouched_same_version);
    assert_ne!(hit_before.score, hit_after.score);
    let terms_one = query_terms("one").unwrap();
    let body = hit_after.version.operation.payload().unwrap();
    let (length, frequency) = measure(body, &terms_one);
    let stale = score(length, frequency, before.documents, before.tokens).unwrap();
    let stale_totals_differs = stale != hit_after.score;
    assert!(stale_totals_differs);

    let latest_red = bridge
        .query(cut4, "red", &full_bridge_options(latest))
        .unwrap();
    let all_red = bridge
        .query(cut4, "red", &full_bridge_options(all))
        .unwrap();
    counters.bridge_calls += 2;
    let suppressed = ["edit/hit", "tomb/hit", "empty/live", "restore/hit"];
    let suppressed_absent = suppressed.iter().all(|entity| {
        !latest_red
            .items
            .iter()
            .any(|hit| hit.version.entity == *entity)
    });
    let suppressed_all_present = suppressed.iter().all(|entity| {
        all_red
            .items
            .iter()
            .any(|hit| hit.version.entity == *entity)
    });
    assert!(suppressed_absent && suppressed_all_present);
    let naive = naive_merge_lists(bridge, cut4, "red", latest).unwrap();
    let correct: BTreeSet<_> = latest_red
        .items
        .iter()
        .map(|hit| hit.version.entity.clone())
        .collect();
    let merged: BTreeSet<_> = naive.iter().map(|hit| hit.version.entity.clone()).collect();
    let merge_extra = merged.difference(&correct).count();
    assert_eq!(merge_extra, 4);
    assert_ne!(naive, latest_red.items);

    let cut6 = full.pin(Some(6)).unwrap();
    let ties = bridge
        .query(cut6, "red", &full_bridge_options(latest))
        .unwrap();
    counters.bridge_calls += 1;
    let position = |entity: &str| {
        ties.items
            .iter()
            .position(|hit| hit.version.entity == entity)
            .unwrap()
    };
    let (a, b, c) = (position("tie/a"), position("tie/b"), position("tie/c"));
    let tie_equal =
        ties.items[a].score == ties.items[b].score && ties.items[b].score == ties.items[c].score;
    let tie_ordered = a < b && b < c;
    assert!(tie_equal && tie_ordered);

    let conj3 = bridge
        .query(cut3, "alpha beta", &full_bridge_options(latest))
        .unwrap();
    let conj4 = bridge
        .query(cut4, "alpha beta", &full_bridge_options(latest))
        .unwrap();
    let conj4_all = bridge
        .query(cut4, "alpha beta", &full_bridge_options(all))
        .unwrap();
    counters.bridge_calls += 3;
    let has =
        |page: &BridgePage, entity: &str| page.items.iter().any(|hit| hit.version.entity == entity);
    let conjunction_ok = has(&conj3, "conj/both")
        && has(&conj3, "conj/edit")
        && has(&conj4, "conj/both")
        && !has(&conj4, "conj/edit")
        && has(&conj4_all, "conj/edit");
    assert!(conjunction_ok);

    PassStats {
        bridge_calls: counters.bridge_calls,
        pages: counters.pages,
        components: counters.components,
        selective: WorkSample::from_page(&selective),
        selective_small_refused,
        selective_index_examined,
        selective_scan_examined,
        dense: WorkSample::from_page(&dense),
        dense_small_refused,
        dense_index_examined,
        dense_scan_examined,
        untouched_before: hit_before.score,
        untouched_after: hit_after.score,
        untouched_same_version,
        stale_totals_score: stale,
        stale_totals_differs,
        merge_total: naive.len(),
        merge_correct: latest_red.total_hits,
        merge_extra,
        suppressed_absent,
        suppressed_all_present,
        tie_equal,
        tie_ordered,
        conjunction_ok,
    }
}

pub fn verify_full(
    bridge: &Composite,
    full: &Store,
    uncovered: &Store,
    cut: Cut,
    text: &str,
    selector: SearchSelector,
    counters: &mut Counters,
) -> BridgePage {
    let page = bridge
        .query(cut, text, &full_bridge_options(selector))
        .unwrap();
    counters.bridge_calls += 1;
    counters.pages += 1;
    let terms = query_terms(text).unwrap();
    verify_components(&page, &terms, counters);
    let indexed = full
        .search(cut, text, &store_options(selector, 256))
        .unwrap();
    let scanned = uncovered
        .search(cut, text, &store_options(selector, 256))
        .unwrap();
    check_page(&page, &indexed, SearchPath::Index);
    check_page(&page, &scanned, SearchPath::Scan);
    assert!(page.next.is_none());
    page
}

fn verify_paged(
    bridge: &Composite,
    full: &Store,
    uncovered: &Store,
    cut: Cut,
    case: PagedCase,
    counters: &mut Counters,
) {
    let terms = query_terms(case.text).unwrap();
    let (mut bridge_after, mut index_after, mut scan_after) = (None, None, None);
    let mut pages = 0;
    loop {
        let bridge_page = bridge
            .query(
                cut,
                case.text,
                &QueryOptions {
                    selector: case.selector,
                    rows: case.rows,
                    examined: 1_000_000,
                    after: bridge_after.clone(),
                },
            )
            .unwrap();
        let index_page = full
            .search(
                cut,
                case.text,
                &SearchOptions {
                    selector: case.selector,
                    rows: case.rows,
                    bytes: qoredb::MAX_FRAME_BYTES,
                    examined: 1_000_000,
                    after: index_after.clone(),
                    scan: false,
                },
            )
            .unwrap();
        let scan_page = uncovered
            .search(
                cut,
                case.text,
                &SearchOptions {
                    selector: case.selector,
                    rows: case.rows,
                    bytes: qoredb::MAX_FRAME_BYTES,
                    examined: 1_000_000,
                    after: scan_after.clone(),
                    scan: false,
                },
            )
            .unwrap();
        counters.bridge_calls += 1;
        counters.pages += 1;
        pages += 1;
        verify_components(&bridge_page, &terms, counters);
        check_page(&bridge_page, &index_page, SearchPath::Index);
        check_page(&bridge_page, &scan_page, SearchPath::Scan);
        bridge_after = bridge_page.next;
        index_after = index_page.next;
        scan_after = scan_page.next;
        assert_eq!(bridge_after.is_some(), index_after.is_some());
        assert_eq!(bridge_after.is_some(), scan_after.is_some());
        if bridge_after.is_none() {
            break;
        }
        assert!(pages < 256, "page continuation did not terminate");
    }
}

fn full_bridge_options(selector: SearchSelector) -> QueryOptions {
    QueryOptions {
        selector,
        rows: 256,
        examined: 1_000_000,
        after: None,
    }
}

fn store_options(selector: SearchSelector, rows: usize) -> SearchOptions {
    SearchOptions {
        selector,
        rows,
        bytes: qoredb::MAX_FRAME_BYTES,
        examined: 1_000_000,
        after: None,
        scan: false,
    }
}

fn check_page(bridge: &BridgePage, store: &SearchPage, path: SearchPath) {
    assert_eq!(store.path, path);
    assert_eq!(bridge.cut, store.cut);
    assert_eq!(bridge.selector, store.selector);
    assert_eq!(bridge.terms, store.terms);
    assert_eq!(bridge.documents, store.documents);
    assert_eq!(bridge.tokens, store.tokens);
    assert_eq!(bridge.total_hits, store.total_hits);
    assert_eq!(bridge.items, store.items);
    assert_eq!(bridge.next.is_some(), store.next.is_some());
}

fn verify_components(page: &BridgePage, terms: &[String], counters: &mut Counters) {
    for hit in &page.items {
        let body = hit
            .version
            .operation
            .payload()
            .expect("search hit must have a live payload");
        let (length, frequency) = measure(body, terms);
        assert!(frequency > 0);
        assert_eq!(
            hit.score,
            score(length, frequency, page.documents, page.tokens).unwrap()
        );
        counters.components += 1;
    }
}
