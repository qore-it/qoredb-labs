use super::*;

use qoredb::VersionId;

#[test]
fn auto_indexes_only_after_three_eligible_first_page_scans() {
    let dir = temp();
    let root = dir.path().join("data");
    seed(&root, 16, &[3, 9]);
    let socket = dir.path().join("db.sock");
    let mut server = Running::managed(&root, &socket, MaintenanceMode::Auto, 16, 1, 1);
    let mut client = server.client();
    let cut = client.pin("main", None).unwrap();
    let parent = client.pin("main", None).unwrap();
    client.fork("draft", &parent).unwrap();
    let draft = client.pin("draft", None).unwrap();

    for _ in 0..3 {
        // A branch search always scans its own lineage and never seeds main.
        assert_eq!(
            client
                .search(
                    &draft,
                    "target",
                    &SearchOptions {
                        rows: 1,
                        ..Default::default()
                    },
                )
                .unwrap()
                .path,
            SearchPath::Scan
        );
        // Dense: 14 of 16 latest documents match.
        let dense = client
            .search(
                &cut,
                "filler",
                &SearchOptions {
                    selector: SearchSelector::One(Selector::Latest),
                    rows: 1,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(dense.path, SearchPath::Scan);
        assert!(dense.total_hits > cut.sequence as usize / 8);
        // Forced: an otherwise eligible first page that asks for the scan path.
        let forced = client
            .search(
                &cut,
                "target",
                &SearchOptions {
                    selector: SearchSelector::One(Selector::Latest),
                    rows: 1,
                    scan: true,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(forced.path, SearchPath::Scan);
        let cursor = forced.next.expect("two target documents continue");
        // Pagination: same shape, but not a first page.
        assert_eq!(
            client
                .search(
                    &cut,
                    "target",
                    &SearchOptions {
                        selector: SearchSelector::One(Selector::Latest),
                        rows: 1,
                        after: Some(cursor),
                        ..Default::default()
                    },
                )
                .unwrap()
                .path,
            SearchPath::Scan
        );
        // Exact and event-time selectors are never index-eligible.
        for selector in [
            SearchSelector::One(Selector::Exact(VersionId {
                transaction: 4,
                ordinal: 0,
            })),
            SearchSelector::One(Selector::EventTime(3)),
        ] {
            assert_eq!(
                client
                    .search(
                        &cut,
                        "target",
                        &SearchOptions {
                            selector,
                            rows: 1,
                            ..Default::default()
                        },
                    )
                    .unwrap()
                    .path,
                SearchPath::Scan
            );
        }
        // A cut shorter than eight cannot seed the index, even with zero hits.
        let short = client.pin("main", Some(7)).unwrap();
        let empty_page = client
            .search(
                &short,
                "missing",
                &SearchOptions {
                    selector: SearchSelector::One(Selector::Latest),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(empty_page.path, SearchPath::Scan);
        assert_eq!(empty_page.total_hits, 0);
        assert_eq!(empty_page.documents, 7);
    }

    let status = client.maintenance().unwrap();
    assert_eq!(status.options.mode, MaintenanceMode::Auto);
    assert_eq!(status.selective_scans, 0, "an ineligible scan was counted");
    assert_no_index(&status);

    for _ in 0..2 {
        assert_eq!(first_page(&mut client, &cut).path, SearchPath::Scan);
    }
    let observed = client.maintenance().unwrap();
    assert_eq!(observed.selective_scans, 2);
    assert_no_index(&observed);
    assert_eq!(first_page(&mut client, &cut).path, SearchPath::Scan);

    let ready = wait_complete(&mut client, 16);
    assert_eq!(ready.options.mode, MaintenanceMode::Auto);
    assert_eq!(ready.options.rows, 16);
    assert_eq!(ready.selective_scans, 3);
    assert!(!ready.text_pending);
    let text = ready.text.expect("text index");
    assert_eq!(text.through, 16);
    assert!(text.complete);
    assert!(ready.text_batches > 0);
    assert_batch_bounds(&ready, 16);

    for selector in [
        SearchSelector::One(Selector::Latest),
        SearchSelector::One(Selector::Oldest),
        SearchSelector::All,
    ] {
        assert_same_answer(&mut client, &cut, "target", selector);
    }
    server.stop();
}

#[test]
fn auto_counts_eligible_transaction_searches() {
    let dir = temp();
    let root = dir.path().join("data");
    seed(&root, 16, &[3, 9]);
    let socket = dir.path().join("db.sock");
    let mut server = Running::managed(&root, &socket, MaintenanceMode::Auto, 16, 1, 1);
    let mut client = server.client();
    let cut = client.pin("main", None).unwrap();

    let page = {
        let mut tx = client.begin_transaction("tx-scans").unwrap();
        let mut last = None;
        for _ in 0..3 {
            last = Some(
                tx.search(
                    "target",
                    &SearchOptions {
                        selector: SearchSelector::One(Selector::Latest),
                        rows: 1,
                        ..Default::default()
                    },
                )
                .unwrap(),
            );
        }
        tx.abort().unwrap();
        last.unwrap()
    };
    assert_eq!(page.path, SearchPath::Scan);
    let status = client.maintenance().unwrap();
    assert_eq!(status.selective_scans, 3);

    let ready = wait_complete(&mut client, 16);
    assert_eq!(ready.selective_scans, 3);
    assert!(ready.text_batches > 0);
    assert_batch_bounds(&ready, 16);
    assert_same_answer(
        &mut client,
        &cut,
        "target",
        SearchSelector::One(Selector::Latest),
    );
    server.stop();
}

#[test]
fn auto_rejects_dense_hit_ratios_at_each_boundary() {
    // Eight documents and two hits: only `total_hits <= cut.sequence/8` fails.
    let dir = temp();
    let root = dir.path().join("data");
    seed(&root, 8, &[2, 5]);
    let socket = dir.path().join("db.sock");
    let mut server = Running::managed(&root, &socket, MaintenanceMode::Auto, 16, 1, 1);
    let mut client = server.client();
    let cut = client.pin("main", None).unwrap();
    for _ in 0..3 {
        let page = first_page(&mut client, &cut);
        assert_eq!(page.path, SearchPath::Scan);
        assert_eq!(page.documents, 8);
        assert_eq!(page.total_hits, 2);
        assert!(page.total_hits as u64 > cut.sequence / 8);
        assert!(page.total_hits as u64 <= page.documents / 4);
    }
    let status = client.maintenance().unwrap();
    assert_eq!(status.selective_scans, 0);
    assert_no_index(&status);
    server.stop();

    // Four documents and two hits: only `total_hits <= documents/4` fails.
    let dir = temp();
    let root = dir.path().join("data");
    seed_four_documents(&root);
    let socket = dir.path().join("db.sock");
    let mut server = Running::managed(&root, &socket, MaintenanceMode::Auto, 16, 1, 1);
    let mut client = server.client();
    let cut = client.pin("main", None).unwrap();
    for _ in 0..3 {
        let page = first_page(&mut client, &cut);
        assert_eq!(page.path, SearchPath::Scan);
        assert_eq!(page.documents, 4);
        assert_eq!(page.total_hits, 2);
        assert!(page.total_hits as u64 <= cut.sequence / 8);
        assert!(page.total_hits as u64 > page.documents / 4);
    }
    let status = client.maintenance().unwrap();
    assert_eq!(status.selective_scans, 0);
    assert_no_index(&status);
    server.stop();
}

#[test]
fn auto_rejects_a_cut_with_fewer_than_four_documents() {
    let dir = temp();
    let root = dir.path().join("data");
    seed_thin(&root);
    let socket = dir.path().join("db.sock");
    let mut server = Running::managed(&root, &socket, MaintenanceMode::Auto, 16, 1, 1);
    let mut client = server.client();
    let cut = client.pin("main", None).unwrap();
    for _ in 0..3 {
        let page = client
            .search(
                &cut,
                "missing",
                &SearchOptions {
                    selector: SearchSelector::One(Selector::Latest),
                    rows: 1,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(page.path, SearchPath::Scan);
        assert_eq!(page.total_hits, 0);
        assert_eq!(page.documents, 3);
        assert!(page.documents < 4);
    }
    let status = client.maintenance().unwrap();
    assert_no_index(&status);
    assert_eq!(status.selective_scans, 0);
    server.stop();
}

#[test]
fn auto_resumes_a_seeded_partial_text_index_without_a_search() {
    let dir = temp();
    let root = dir.path().join("data");
    seed(&root, 16, &[3, 9]);
    let mut store = Store::open(&root, StoreOptions::default()).unwrap();
    let seeded = store.index_text(Some(2)).unwrap();
    assert_eq!(seeded.through, 2);
    assert!(!seeded.complete);
    drop(store);

    let socket = dir.path().join("db.sock");
    let mut server = Running::managed(&root, &socket, MaintenanceMode::Auto, 16, 1, 1);
    let mut client = server.client();
    let ready = wait_complete(&mut client, 16);
    let text = ready.text.expect("text index");
    assert_eq!(text.through, 16);
    assert!(text.complete);
    assert!(!ready.text_pending);
    assert!(ready.text_batches > 0);
    assert_batch_bounds(&ready, 16);
    server.stop();
}
