#[path = "score_bands/check.rs"]
mod check;
#[path = "score_bands/control.rs"]
mod control;
#[path = "score_bands/cursor.rs"]
mod cursor;
#[path = "score_bands/fallback.rs"]
mod fallback;
#[path = "score_bands/fixture.rs"]
mod fixture;
#[path = "score_bands/format.rs"]
mod format;
#[path = "score_bands/manifest.rs"]
mod manifest;
#[path = "score_bands/model.rs"]
mod model;
#[path = "score_bands/negative.rs"]
mod negative;
#[path = "score_bands/oracle.rs"]
mod oracle;
#[path = "score_bands/policy.rs"]
mod policy;
#[path = "score_bands/query.rs"]
mod query;
#[path = "score_bands/report.rs"]
mod report;
#[path = "score_bands/shortcuts.rs"]
mod shortcuts;
#[path = "score_bands/storage.rs"]
mod storage;
#[path = "score_bands/stream.rs"]
mod stream;
#[path = "score_bands/work.rs"]
mod work;

use fixture::{PREFIX_END, commit_all, copy_tree, initial_requests, late_request, read_feed};
use format::{BuildStats, Policy, Refusal};
use model::Model;
use negative::NegativeInputs;
use qoredb::{SearchSelector, Selector, Store};
use qoredb_goals::canonical::sha256_hex;
use query::QueryOptions;
use report::ReportInput;

const PLAN: &[u8] = include_bytes!("../../../docs/research/score-bands-protocol.md");

fn query_page(
    model: &Model,
    cut: qoredb::Cut,
    text: &str,
    selector: SearchSelector,
    rows: usize,
    after: Option<String>,
) -> query::ModelPage {
    model
        .query(
            cut,
            text,
            &QueryOptions {
                selector,
                rows,
                examined: 100_000,
                after,
                policy: Policy::open(),
            },
        )
        .unwrap()
}

#[test]
fn generated_score_bands_match_store_controls_and_refuse_gaps() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source_dir = root.join("source");
    let full_dir = root.join("full");
    let model_root = root.join("model");
    let requests = initial_requests();
    assert_eq!(requests.len(), 65);

    let mut source = Store::create(&source_dir, Default::default()).unwrap();
    let _receipts = commit_all(&mut source, &requests);
    assert_eq!(source.info().unwrap().head, 65);
    let cut65 = source.pin(Some(65)).unwrap();
    let initial_txs = read_feed(&source, cut65);
    assert_eq!(initial_txs.len(), 65);
    let store_id = source.info().unwrap().store_id.to_string();

    let mut prefix_build = BuildStats::default();
    let mut seed = Model::create(&model_root, &store_id, &mut prefix_build).unwrap();
    for tx in &initial_txs[..PREFIX_END as usize] {
        seed.apply(tx, &mut prefix_build).unwrap();
    }
    assert_eq!(seed.through(), PREFIX_END);
    let prefix_pin = seed.manifest_pin();
    drop(seed);
    let (mut extended, _) = Model::open(&model_root, &prefix_pin).unwrap();
    let mut extension_build = BuildStats::default();
    for tx in &initial_txs[PREFIX_END as usize..65] {
        extended.apply(tx, &mut extension_build).unwrap();
    }
    assert_eq!(extended.through(), 65);
    assert_eq!(extension_build.transactions, 62);
    let model = extended;

    drop(source);
    copy_tree(&source_dir, &full_dir);
    let mut uncovered = Store::open(&source_dir, Default::default()).unwrap();
    let mut full = Store::open(&full_dir, Default::default()).unwrap();
    let progress = full.index_text(None).unwrap();
    assert!(progress.complete);
    assert_eq!(progress.through, 65);
    drop(full);
    let mut full = Store::open(&full_dir, Default::default()).unwrap();

    let extended_pin = model.manifest_pin();
    let (mut reopened, _) = Model::open(&model_root, &extended_pin).unwrap();
    let mut reopen_equal = true;
    for (text, selector, rows) in [
        ("red", SearchSelector::One(Selector::Latest), 8),
        ("red", SearchSelector::All, 7),
        ("adv", SearchSelector::One(Selector::Latest), 5),
        ("zephyr", SearchSelector::One(Selector::Latest), 1),
    ] {
        let a = query_page(&model, cut65, text, selector, rows, None);
        let b = query_page(&reopened, cut65, text, selector, rows, None);
        reopen_equal &= a.cut == b.cut
            && a.selector == b.selector
            && a.terms == b.terms
            && a.items == b.items
            && a.next == b.next
            && a.documents == b.documents
            && a.tokens == b.tokens
            && a.examined == b.examined;
    }
    assert!(reopen_equal);

    let mut matrix = check::verify_matrix(&reopened, &full, &uncovered, &initial_txs);
    let work = work::verify_work(&reopened, &full, &uncovered, &initial_txs);
    let policy = policy::verify_policy(&reopened, &full, &initial_txs);
    let shortcuts = shortcuts::verify_shortcuts(&initial_txs);
    let suffix_rebuild = shortcuts::verify_suffix_control(&initial_txs);
    let (tie_equal, tie_ordered) = check::verify_cross_tie(root);
    matrix.cross_group_tie_equal = tie_equal;
    matrix.cross_group_tie_ordered = tie_ordered;

    let model_pin = reopened.manifest_pin();
    let negative = negative::verify(NegativeInputs {
        root,
        model_root: &model_root,
        manifest_pin: &model_pin,
        cut65,
        full: &full,
    });

    let coverage_refused_before_late = matches!(
        reopened.query(
            qoredb::Cut {
                store_id: cut65.store_id,
                sequence: 66,
            },
            "red",
            &QueryOptions::default(),
        ),
        Err(Refusal::Coverage {
            requested: 66,
            covered: 65
        })
    );
    assert!(coverage_refused_before_late);

    let late = late_request();
    let late_receipt = uncovered.commit(&late).unwrap();
    assert_eq!(late_receipt.sequence, 66);
    assert_eq!(full.commit(&late).unwrap(), late_receipt);
    let cut66 = uncovered.pin(Some(66)).unwrap();
    let all_txs = read_feed(&uncovered, cut66);
    assert_eq!(all_txs.len(), 66);
    assert_eq!(&all_txs[..65], &initial_txs[..]);

    let before_publication = query_page(
        &reopened,
        cut65,
        "red",
        SearchSelector::One(Selector::Latest),
        256,
        None,
    );
    let oracle_pin = oracle::rerank(
        &all_txs,
        65,
        "red",
        SearchSelector::One(Selector::Latest),
        &Policy::open(),
    )
    .unwrap();
    assert_eq!(before_publication.items, oracle_pin.items);

    let mut late_build = BuildStats::default();
    reopened.apply(&all_txs[65], &mut late_build).unwrap();
    assert_eq!(reopened.through(), 66);
    let late_ctx = check::StoreContext {
        model: &reopened,
        full: &full,
        uncovered: &uncovered,
        transactions: &all_txs,
    };
    for selector in [SearchSelector::One(Selector::Latest), SearchSelector::All] {
        check::verify_case(
            &late_ctx,
            &check::CaseRequest {
                cut_sequence: 66,
                text: "red",
                selector,
                policy: &Policy::open(),
            },
            &mut matrix,
        );
    }
    let late_extended_matches = {
        let model_cut = query_page(
            &reopened,
            cut66,
            "adv",
            SearchSelector::One(Selector::Latest),
            256,
            None,
        );
        let oracle_cut = oracle::rerank(
            &all_txs,
            66,
            "adv",
            SearchSelector::One(Selector::Latest),
            &Policy::open(),
        )
        .unwrap();
        model_cut.items == oracle_cut.items
    };
    assert!(late_extended_matches);

    let late_pin = reopened.manifest_pin();
    let (final_reader, open_stats) = Model::open(&model_root, &late_pin).unwrap();
    let old_page = query_page(
        &final_reader,
        cut65,
        "red",
        SearchSelector::One(Selector::Latest),
        256,
        None,
    );
    let late_pin_matches = old_page.items == oracle_pin.items
        && old_page.next == before_publication.next
        && old_page.documents == before_publication.documents
        && old_page.tokens == before_publication.tokens;
    assert!(late_pin_matches);
    let manifest_summary = reopened.manifest_summary();
    let events: u64 = initial_txs
        .iter()
        .map(|tx| tx.events.len() as u64)
        .sum::<u64>()
        + all_txs[65].events.len() as u64;
    let retained = report::scan_retained(&model_root);
    let protocol_sha256 = sha256_hex(PLAN);
    report::emit(&ReportInput {
        protocol_sha256: &protocol_sha256,
        prefix_build: &prefix_build,
        extension_build: &extension_build,
        late_build: &late_build,
        open: &open_stats,
        retained: &retained,
        manifest: &manifest_summary,
        meta: reopened.meta(),
        matrix: &matrix,
        work: &work,
        policy: &policy,
        shortcuts: &shortcuts,
        negative: &negative,
        suffix_rebuild: &suffix_rebuild,
        transactions: all_txs.len(),
        events,
        reopen_equal,
        late_pin_matches,
        late_extended_matches,
        coverage_refused_before_late,
    });
}
