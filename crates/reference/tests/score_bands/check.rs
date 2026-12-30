use qoredb::{
    Cut, SearchHit, SearchOptions, SearchPath, SearchSelector, Selector, Store, Transaction,
};
use serde::Serialize;
use std::path::Path;

use super::fixture::{commit_all, copy_tree, cross_tie_requests, read_feed};
use super::format::*;
use super::model::Model;
use super::oracle;
use super::query::QueryOptions;

#[derive(Clone, Debug, Default, Serialize)]
pub struct WorkSample {
    pub term_keys_parsed: u64,
    pub publication_comparisons: u64,
    pub groups_enumerated: u64,
    pub empty_groups: u64,
    pub members_parsed: u64,
    pub docs_read: u64,
    pub files_read: u64,
    pub files_probed: u64,
    pub bytes_read: u64,
    pub policy_versions: u64,
    pub fallback_versions: u64,
    pub fallback_files: u64,
    pub fallback: bool,
    pub examined: u64,
    pub returned: usize,
    pub next: bool,
    pub rows: usize,
}

impl WorkSample {
    pub fn from_page(page: &super::query::ModelPage, rows: usize) -> Self {
        assert_eq!(page.examined, page.work.examined());
        Self::from_stats(&page.work, page.items.len(), page.next.is_some(), rows)
    }

    pub fn from_stats(stats: &QueryStats, returned: usize, next: bool, rows: usize) -> Self {
        Self {
            term_keys_parsed: stats.term_keys_parsed,
            publication_comparisons: stats.publication_comparisons,
            groups_enumerated: stats.groups_enumerated,
            empty_groups: stats.empty_groups,
            members_parsed: stats.members_parsed,
            docs_read: stats.docs_read,
            files_read: stats.files_read,
            files_probed: stats.files_probed,
            bytes_read: stats.bytes_read,
            policy_versions: stats.policy_versions,
            fallback_versions: stats.fallback_versions,
            fallback_files: stats.fallback_files,
            fallback: stats.fallback,
            examined: stats.examined(),
            returned,
            next,
            rows,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct MatrixStats {
    pub model_calls: usize,
    pub pages: usize,
    pub components: usize,
    pub conjunction_ok: bool,
    pub tie_same_group_equal: bool,
    pub tie_same_group_ordered: bool,
    pub cross_group_tie_equal: bool,
    pub cross_group_tie_ordered: bool,
}

pub(super) fn store_options(selector: SearchSelector, rows: usize, scan: bool) -> SearchOptions {
    SearchOptions {
        selector,
        rows,
        examined: 1_000_000,
        scan,
        ..SearchOptions::default()
    }
}

pub struct StoreContext<'a> {
    pub model: &'a Model,
    pub full: &'a Store,
    pub uncovered: &'a Store,
    pub transactions: &'a [Transaction],
}

pub struct CaseRequest<'a> {
    pub cut_sequence: u64,
    pub text: &'a str,
    pub selector: SearchSelector,
    pub policy: &'a Policy,
}

struct PagedRequest<'a> {
    cut: Cut,
    sequence: u64,
    text: &'a str,
    selector: SearchSelector,
    rows: usize,
    policy: &'a Policy,
}

pub fn verify_case(ctx: &StoreContext<'_>, req: &CaseRequest<'_>, matrix: &mut MatrixStats) {
    let CaseRequest {
        cut_sequence,
        text,
        selector,
        policy,
    } = req;
    let cut = ctx.full.pin(Some(*cut_sequence)).unwrap();
    let options = QueryOptions {
        selector: *selector,
        rows: 256,
        examined: 100_000,
        after: None,
        policy: (*policy).clone(),
    };
    let page = ctx.model.query(cut, text, &options).unwrap();
    matrix.model_calls += 1;
    matrix.pages += 1;
    let oracle = oracle::rerank(ctx.transactions, *cut_sequence, text, *selector, policy).unwrap();
    assert_eq!(
        page.documents, oracle.documents,
        "documents {text} cut {cut_sequence}"
    );
    assert_eq!(
        page.tokens, oracle.tokens,
        "tokens {text} cut {cut_sequence}"
    );
    assert_eq!(
        page.items, oracle.items,
        "oracle mismatch {text} cut {cut_sequence} {selector:?}"
    );
    matrix.components += page.items.len();
    if policy.denied.is_empty() {
        let index = ctx
            .full
            .search(cut, text, &store_options(*selector, 256, false))
            .unwrap();
        assert_eq!(index.path, SearchPath::Index);
        assert_eq!(
            page.items, index.items,
            "index mismatch {text} cut {cut_sequence}"
        );
        let scan = ctx
            .uncovered
            .search(cut, text, &store_options(*selector, 256, true))
            .unwrap();
        assert_eq!(scan.path, SearchPath::Scan);
        assert_eq!(
            page.items, scan.items,
            "scan mismatch {text} cut {cut_sequence}"
        );
    }
}

pub fn verify_matrix(
    model: &Model,
    full: &Store,
    uncovered: &Store,
    transactions: &[Transaction],
) -> MatrixStats {
    let ctx = StoreContext {
        model,
        full,
        uncovered,
        transactions,
    };
    let mut matrix = MatrixStats::default();
    let latest = SearchSelector::One(Selector::Latest);
    let all = SearchSelector::All;
    for cut in [2u64, 3, 4, 5, 6, 65] {
        for selector in [latest, all] {
            for text in [
                "red",
                "adv",
                "zephyr",
                "alpha beta",
                "alpha",
                "one",
                "missing",
            ] {
                verify_case(
                    &ctx,
                    &CaseRequest {
                        cut_sequence: cut,
                        text,
                        selector,
                        policy: &Policy::open(),
                    },
                    &mut matrix,
                );
            }
        }
    }
    let cut65 = full.pin(Some(65)).unwrap();
    let paged = [
        (65u64, "red", latest, 8usize),
        (65, "red", all, 7),
        (65, "zephyr", latest, 1),
        (65, "adv", latest, 8),
        (65, "alpha beta", latest, 1),
        (4, "alpha beta", all, 1),
    ];
    for (sequence, text, selector, rows) in paged {
        let cut = full.pin(Some(sequence)).unwrap();
        let all_hits = verify_paged(
            &ctx,
            &PagedRequest {
                cut,
                sequence,
                text,
                selector,
                rows,
                policy: &Policy::open(),
            },
            &mut matrix,
        );
        let oracle =
            oracle::rerank(transactions, sequence, text, selector, &Policy::open()).unwrap();
        assert_eq!(all_hits, oracle.items);
    }
    let conj3 = model
        .query(cut65, "alpha beta", &QueryOptions::default())
        .unwrap();
    let conj3_correct = conj3.items.len() == 1 && conj3.items[0].version.entity == "conj/both";
    matrix.conjunction_ok = conj3_correct;
    let ties_cut = full.pin(Some(65)).unwrap();
    let latest_red = model
        .query(
            ties_cut,
            "red",
            &QueryOptions {
                rows: 256,
                ..QueryOptions::default()
            },
        )
        .unwrap();
    let position = |entity: &str| {
        latest_red
            .items
            .iter()
            .position(|h| h.version.entity == entity)
    };
    if let (Some(a), Some(b), Some(c)) = (position("tie/a"), position("tie/b"), position("tie/c")) {
        matrix.tie_same_group_equal = latest_red.items[a].score == latest_red.items[b].score
            && latest_red.items[b].score == latest_red.items[c].score;
        matrix.tie_same_group_ordered = a < b && b < c;
    }
    assert!(matrix.tie_same_group_equal && matrix.tie_same_group_ordered);
    assert!(matrix.conjunction_ok);
    matrix
}

fn verify_paged(
    ctx: &StoreContext<'_>,
    req: &PagedRequest<'_>,
    matrix: &mut MatrixStats,
) -> Vec<SearchHit> {
    let PagedRequest {
        cut,
        sequence,
        text,
        selector,
        rows,
        policy,
    } = req;
    let mut all = Vec::new();
    let mut after: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let options = QueryOptions {
            selector: *selector,
            rows: *rows,
            examined: 100_000,
            after: after.clone(),
            policy: (*policy).clone(),
        };
        let page = ctx.model.query(*cut, text, &options).unwrap();
        matrix.model_calls += 1;
        matrix.pages += 1;
        pages += 1;
        assert!(pages < 100);
        let oracle = oracle::rerank(ctx.transactions, *sequence, text, *selector, policy).unwrap();
        let start = all.len();
        assert_eq!(
            page.items,
            oracle.items[start..start + page.items.len()],
            "page slice {text} cut {sequence}"
        );
        matrix.components += page.items.len();
        assert_eq!(page.documents, oracle.documents);
        assert_eq!(page.tokens, oracle.tokens);
        let next = page.next.clone();
        all.extend(page.items);
        match next {
            Some(token) => after = Some(token),
            None => break,
        }
    }
    let first = QueryOptions {
        selector: *selector,
        rows: *rows,
        examined: 100_000,
        after: None,
        policy: (*policy).clone(),
    };
    let left = ctx.model.query(*cut, text, &first).unwrap();
    let right = ctx.model.query(*cut, text, &first).unwrap();
    assert_eq!(left.items, right.items);
    assert_eq!(left.next, right.next);
    if let Some(next) = &left.next {
        let second = QueryOptions {
            after: Some(next.clone()),
            ..first.clone()
        };
        let page2 = ctx.model.query(*cut, text, &second).unwrap();
        let page2_again = ctx.model.query(*cut, text, &second).unwrap();
        assert_eq!(page2.items, page2_again.items);
        assert_eq!(page2.next, page2_again.next);
    }
    all
}
pub fn verify_cross_tie(root: &Path) -> (bool, bool) {
    let source_dir = root.join("tie_source");
    let full_dir = root.join("tie_full");
    let model_dir = root.join("tie_model");
    let requests = cross_tie_requests();
    let mut source = Store::create(&source_dir, Default::default()).unwrap();
    commit_all(&mut source, &requests);
    let cut = source.pin(None).unwrap();
    let txs = read_feed(&source, cut);
    drop(source);
    copy_tree(&source_dir, &full_dir);
    let mut full = Store::open(&full_dir, Default::default()).unwrap();
    full.index_text(None).unwrap();
    let mut build = BuildStats::default();
    let mut model = Model::create(&model_dir, &cut.store_id.to_string(), &mut build).unwrap();
    model.apply(&txs[0], &mut build).unwrap();
    let options = QueryOptions {
        rows: 10,
        ..QueryOptions::default()
    };
    let page = model.query(cut, "red", &options).unwrap();
    let oracle = oracle::rerank(
        &txs,
        1,
        "red",
        SearchSelector::One(Selector::Latest),
        &Policy::open(),
    )
    .unwrap();
    assert_eq!(page.items, oracle.items);
    let index = full
        .search(
            cut,
            "red",
            &store_options(SearchSelector::One(Selector::Latest), 10, false),
        )
        .unwrap();
    assert_eq!(page.items, index.items);
    let a = page
        .items
        .iter()
        .position(|h| h.version.entity == "z/a")
        .unwrap();
    let b = page
        .items
        .iter()
        .position(|h| h.version.entity == "z/b")
        .unwrap();
    let left = page.items[a].score;
    let right = page.items[b].score;
    let equal = u128::from(left.numerator) * u128::from(right.denominator)
        == u128::from(right.numerator) * u128::from(left.denominator);
    let ordered = a < b;
    assert!(equal && ordered, "cross group tie {page:?}");
    (equal, ordered)
}
