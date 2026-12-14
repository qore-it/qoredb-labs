use super::records::{BUCKETS, DOCS, POSTINGS, TOTALS, bucket};
use super::*;
use crate::{CommitRequest, Mutation, Operation, PageLimits, StoreOptions};
use std::collections::BTreeMap;

fn fresh() -> (tempfile::TempDir, Store) {
    let parent = tempfile::tempdir().unwrap();
    let db = Store::create(parent.path().join("data"), StoreOptions::default()).unwrap();
    (parent, db)
}

fn put(key: &str, payload: &str, time: i64) -> Mutation {
    Mutation {
        entity: key.into(),
        event_time: Some(time),
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

fn deleted(key: &str, time: i64) -> Mutation {
    Mutation {
        operation: Operation::Delete {
            reason: "red".into(),
        },
        ..put(key, "", time)
    }
}

fn append(db: &mut Store, mutations: Vec<Mutation>) -> Cut {
    let before = db.info().unwrap();
    let input = CommitRequest {
        request_id: format!("input/{}", before.head),
        mutations,
    };
    let ack = db.commit(&input).unwrap();
    assert_eq!(db.commit(&input).unwrap(), ack);
    db.pin(None).unwrap()
}

fn both(db: &Store, cut: Cut, text: &str, selector: SearchSelector) -> SearchPage {
    let mut options = SearchOptions {
        selector,
        ..Default::default()
    };
    let indexed = db.search(cut, text, &options).unwrap();
    options.scan = true;
    let scan = db.search(cut, text, &options).unwrap();
    assert_eq!(scan.path, SearchPath::Scan);
    assert_eq!(indexed.path, SearchPath::Index);
    assert_eq!(indexed.items, scan.items, "{cut:?} {selector:?} {text}");
    assert_eq!(indexed.next, scan.next);
    assert_eq!(indexed.total_hits, scan.total_hits);
    assert_eq!(indexed.documents, scan.documents);
    assert_eq!(indexed.tokens, scan.tokens);
    indexed
}

#[test]
fn historical_cuts_match_frame_replay_through_resume_and_incremental_updates() {
    let (dir, mut db) = fresh();
    let root = dir.path().join("data");
    assert_eq!(db.text_progress().unwrap(), None);
    for i in 1..=35 {
        let entity = format!("order/{}", i % 7);
        let event = if i % 5 == 0 {
            deleted(&entity, i)
        } else {
            put(
                &entity,
                ["", "RED plum", "blue", "red blue red"][i as usize % 4],
                i % 4,
            )
        };
        append(&mut db, vec![event, put("shared", "blue green", i)]);
    }
    let original = db.info().unwrap();
    let part = db.index_text(Some(17)).unwrap();
    assert_eq!(part.through, 17);
    assert!(!part.complete);
    assert_eq!(db.info().unwrap(), original);
    drop(db);
    let mut db = Store::open(&root, StoreOptions::default()).unwrap();
    assert_eq!(db.text_progress().unwrap(), Some(part));
    let latest = SearchSelector::One(Selector::Latest);
    both(&db, db.pin(Some(17)).unwrap(), "blue", latest);
    let tail = append(&mut db, vec![put("late", "plum", -5)]);
    let unindexed = db.search(tail, "plum", &SearchOptions::default()).unwrap();
    assert_eq!(unindexed.path, SearchPath::Scan);
    assert!(unindexed.items.iter().any(|h| h.version.entity == "late"));
    assert_eq!(db.index_text(None).unwrap().through, tail.sequence);
    let cut = append(&mut db, vec![deleted("late", -5), put("shared", "red", 0)]);
    let state = db.text_progress().unwrap().unwrap();
    assert_eq!(state.through, cut.sequence);
    assert_eq!(state.versions, db.info().unwrap().events);
    assert_eq!(db.index_text(None).unwrap(), state);
    db.audit_page(cut, 0, PageLimits::default()).unwrap();
    for sequence in 0..=cut.sequence {
        let at = db.pin(Some(sequence)).unwrap();
        for view in [
            latest,
            SearchSelector::One(Selector::Oldest),
            SearchSelector::All,
        ] {
            for query in ["rEd", "blue", "blue RED blue", "missing"] {
                both(&db, at, query, view);
            }
        }
    }
}

#[test]
fn late_events_ties_and_restores_keep_the_two_time_axes_distinct() {
    let (_dir, mut db) = fresh();
    db.index_text(None).unwrap();
    append(&mut db, vec![put("a", "red", 40), put("b", "green", 10)]);
    let past = append(&mut db, vec![put("a", "blue", 30)]);
    let tie = append(&mut db, vec![deleted("a", 30)]);
    let restored = append(
        &mut db,
        vec![Mutation {
            event_time: None,
            operation: Operation::Restore {
                payload: String::new(),
            },
            ..put("a", "", 0)
        }],
    );
    let read = |cut, query, selector| {
        let opts = SearchOptions {
            selector: SearchSelector::One(selector),
            ..Default::default()
        };
        db.search(cut, query, &opts).unwrap()
    };
    assert_eq!(read(past, "blue", Selector::EventTime(30)).total_hits, 1);
    assert_eq!(read(tie, "blue", Selector::EventTime(30)).total_hits, 0);
    assert_eq!(read(restored, "red", Selector::EventTime(30)).total_hits, 0);
    let effective = read(restored, "red", Selector::EventTime(40));
    assert_eq!(effective.items[0].version.id.transaction, 1);
    let exact = Selector::Exact(VersionId {
        transaction: 1,
        ordinal: 1,
    });
    assert_eq!(read(restored, "green", exact).documents, 1);
    assert_eq!(read(db.pin(Some(0)).unwrap(), "green", exact).total_hits, 0);
    let now = read(restored, "red", Selector::Latest);
    assert_eq!((now.documents, now.tokens, now.total_hits), (2, 1, 0));
    let older = both(&db, restored, "red", SearchSelector::All);
    assert_eq!((older.documents, older.tokens, older.total_hits), (4, 3, 1));
    assert_eq!(
        older.items[0].score,
        SearchScore {
            numerator: 12,
            denominator: 27
        }
    );
    db.audit_page(restored, 0, PageLimits::default()).unwrap();
}

#[test]
fn collision_and_high_vocabulary_never_stand_in_for_exact_terms() {
    let mut seen = BTreeMap::new();
    let (first, second) = (0..=65536)
        .find_map(|i| {
            let word = format!("word{i}");
            seen.insert(bucket(&word), word.clone())
                .map(|prior| (prior, word))
        })
        .unwrap();
    assert_ne!(first, second);
    let many = (0..550)
        .map(|i| format!("term{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let (_dir, mut db) = fresh();
    append(&mut db, vec![put("a", &first, 0), put("b", &second, 1)]);
    let cut = append(&mut db, vec![put("c", &many, 2)]);
    let index = db.index_text(None).unwrap();
    assert_eq!(index.postings, 3);
    let result = both(&db, cut, &second, SearchSelector::All);
    assert_eq!(result.examined, 3);
    assert_eq!(result.total_hits, 1);
    assert_eq!(result.items[0].version.entity, "b");
    assert_eq!(
        both(&db, cut, "term1 term549", SearchSelector::All).total_hits,
        1
    );
    assert_eq!(
        both(&db, cut, "term1 absent", SearchSelector::All).total_hits,
        0
    );
}

#[test]
fn cursor_is_bound_to_the_query_not_the_access_path_or_page_size() {
    let (_dir, mut db) = fresh();
    let cut = append(
        &mut db,
        vec![put("b", "BÉRRY, red", 0), put("a", "red bérry", 1)],
    );
    let mut opts = SearchOptions {
        rows: 1,
        ..Default::default()
    };
    let first = db.search(cut, "red Bérry", &opts).unwrap();
    assert_eq!(first.items[0].version.entity, "a");
    db.index_text(None).unwrap();
    opts.after = first.next;
    opts.rows = 20;
    let next = db.search(cut, "BÉRRY RED bérry", &opts).unwrap();
    assert_eq!(next.path, SearchPath::Index);
    assert_eq!(next.items[0].version.entity, "b");
    assert_eq!(next.next, None);
    assert!(matches!(
        db.search(cut, "red", &opts),
        Err(Error::Invalid(_))
    ));
    opts.selector = SearchSelector::All;
    assert!(matches!(
        db.search(cut, "red bérry", &opts),
        Err(Error::Invalid(_))
    ));
    let latest = append(&mut db, vec![put("z", "unrelated", 2)]);
    assert!(matches!(
        db.search(latest, "red bérry", &opts),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn limits_refuse_incomplete_ranking_and_sparse_search_skips_other_frames() {
    let (_dir, mut db) = fresh();
    db.index_text(None).unwrap();
    append(&mut db, vec![put("a", "common unique", 0)]);
    let cut = append(&mut db, vec![put("b", &"common ".repeat(4096), 1)]);
    let mut opts = SearchOptions {
        examined: 1,
        rows: 1,
        ..Default::default()
    };
    assert!(matches!(
        db.search(cut, "common", &opts),
        Err(Error::Limit(_))
    ));
    let one = db.search(cut, "unique common", &opts).unwrap();
    assert_eq!(one.examined, 1);
    assert!(one.decoded_bytes < 1024);
    opts.scan = true;
    assert!(matches!(
        db.search(cut, "unique common", &opts),
        Err(Error::Limit(_))
    ));
    opts.examined = 2;
    let scan = db.search(cut, "unique common", &opts).unwrap();
    assert_eq!(one.items, scan.items);
    assert!(scan.decoded_bytes > 28000);
    opts.bytes = 1;
    assert!(matches!(
        db.search(cut, "unique", &opts),
        Err(Error::Limit(_))
    ));
    assert!(db.search(cut, "....", &opts).is_err());
    assert!(
        db.search(cut, "a b c d e f g h i j k l m n o p q", &opts)
            .is_err()
    );
    assert!(db.info().is_ok());
}

#[test]
fn index_damage_is_not_zero_hits_and_explicit_scan_is_independent() {
    for problem in [
        "bucket",
        "posting",
        "stats",
        "document",
        "wrong-key",
        "checksum",
    ] {
        let (_dir, mut db) = fresh();
        let cut = append(&mut db, vec![put("a", "red", 1)]);
        db.index_text(None).unwrap();
        let tx = db.begin_write().unwrap();
        let b = bucket("red");
        match problem {
            "bucket" => {
                tx.open_table(BUCKETS).unwrap().remove(b).unwrap();
            }
            "posting" => {
                tx.open_table(POSTINGS).unwrap().remove((b, 1, 0)).unwrap();
            }
            "stats" => {
                tx.open_table(TOTALS)
                    .unwrap()
                    .insert(1, b"wrong".as_slice())
                    .unwrap();
            }
            "document" => {
                tx.open_table(DOCS).unwrap().remove((1, 0)).unwrap();
            }
            "wrong-key" => {
                let mut postings = tx.open_table(POSTINGS).unwrap();
                let entry = postings.remove((b, 1, 0)).unwrap().unwrap().value();
                postings.insert((b, 1, 1), entry).unwrap();
            }
            _ => {
                tx.open_table(BUCKETS)
                    .unwrap()
                    .insert(b, (1, [0; 32]))
                    .unwrap();
            }
        }
        tx.commit().unwrap();
        let scan = SearchOptions {
            scan: true,
            ..Default::default()
        };
        assert_eq!(db.search(cut, "red", &scan).unwrap().total_hits, 1);
        assert!(
            matches!(
                db.search(cut, "red", &SearchOptions::default()),
                Err(Error::Corrupt(_))
            ),
            "{problem}"
        );
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    }
}

#[test]
fn auditing_recomputes_statistics_even_with_valid_record_checksums() {
    let (_dir, mut db) = fresh();
    let cut = append(&mut db, vec![put("a", "red", 1)]);
    db.index_text(None).unwrap();
    let tx = db.begin_write().unwrap();
    let wrong = records::encode(cut.store_id, ("totals", 1), &records::Totals::default()).unwrap();
    tx.open_table(TOTALS)
        .unwrap()
        .insert(1, wrong.as_slice())
        .unwrap();
    tx.commit().unwrap();
    assert!(matches!(
        db.audit_page(cut, 0, PageLimits::default()),
        Err(Error::Corrupt(
            "audit: text statistics disagree with authority"
        ))
    ));
}

#[test]
fn rebuilding_a_damaged_index_does_not_replace_transactions_or_retry_identity() {
    let (dir, mut db) = fresh();
    let original = CommitRequest {
        request_id: "batch".into(),
        mutations: vec![put("a", "red", 1), put("b", "red", 2)],
    };
    let receipt = db.commit(&original).unwrap();
    let cut = append(&mut db, vec![put("b", "blue", 3)]);
    let info = db.info().unwrap();
    let full = db.index_text(None).unwrap();
    let damaged = db.begin_write().unwrap();
    damaged
        .open_table(POSTINGS)
        .unwrap()
        .remove((bucket("red"), 1, 0))
        .unwrap();
    damaged.commit().unwrap();
    assert!(matches!(db.index_text(None), Err(Error::Corrupt(_))));
    assert!(matches!(
        db.rebuild_text_index(None),
        Err(Error::NeedsRecovery)
    ));
    drop(db);
    let mut db = Store::open(dir.path().join("data"), StoreOptions::default()).unwrap();
    let partial = db.rebuild_text_index(Some(1)).unwrap();
    assert_eq!(partial.through, 1);
    assert_eq!(db.index_text(None).unwrap(), full);
    let red = both(&db, cut, "red", SearchSelector::One(Selector::Latest));
    assert_eq!(red.total_hits, 1);
    assert_eq!(red.items[0].version.entity, "a");
    assert_eq!(db.commit(&original).unwrap(), receipt);
    assert_eq!(db.info().unwrap(), info);
    db.audit_page(cut, 0, PageLimits::default()).unwrap();
}

#[test]
fn index_update_failure_rolls_back_the_business_transaction() {
    let (dir, mut db) = fresh();
    let cut = append(&mut db, vec![put("a", "red", 1)]);
    db.index_text(None).unwrap();
    let damaged = db.begin_write().unwrap();
    damaged
        .open_table(BUCKETS)
        .unwrap()
        .insert(bucket("red"), (1, [0; 32]))
        .unwrap();
    damaged.commit().unwrap();
    let input = CommitRequest {
        request_id: "fail".into(),
        mutations: vec![put("b", "blue", 2), put("c", "red", 2)],
    };
    assert!(matches!(db.commit(&input), Err(Error::Corrupt(_))));
    drop(db);
    let mut db = Store::open(dir.path().join("data"), StoreOptions::default()).unwrap();
    assert_eq!(db.pin(None).unwrap(), cut);
    assert_eq!(db.point(cut, "b", Selector::Latest).unwrap(), None);
    db.rebuild_text_index(None).unwrap();
    assert_eq!(db.commit(&input).unwrap().sequence, 2);
    let after = db.pin(None).unwrap();
    assert_eq!(both(&db, after, "blue", SearchSelector::All).total_hits, 1);
    assert_eq!(both(&db, after, "red", SearchSelector::All).total_hits, 2);
}

#[test]
fn a_checksum_valid_old_interval_cannot_resurrect_a_deleted_document() {
    let (_dir, mut db) = fresh();
    append(&mut db, vec![put("a", "red", 1), put("b", "blue", 1)]);
    db.index_text(None).unwrap();
    let original = {
        use redb::ReadableDatabase;
        let tx = db.db.begin_read().unwrap();
        tx.open_table(DOCS)
            .unwrap()
            .get((1, 0))
            .unwrap()
            .unwrap()
            .value()
            .to_vec()
    };
    let cut = append(&mut db, vec![deleted("a", 2)]);
    let tx = db.begin_write().unwrap();
    tx.open_table(DOCS)
        .unwrap()
        .insert((1, 0), original.as_slice())
        .unwrap();
    tx.commit().unwrap();
    assert!(matches!(
        db.search(cut, "red", &SearchOptions::default()),
        Err(Error::Corrupt("text hit is not the selected version"))
    ));
}

#[test]
fn nonmatches_change_the_score_without_changing_the_hit() {
    let (_dir, mut db) = fresh();
    db.index_text(None).unwrap();
    let a = append(&mut db, vec![put("m", "one", 1)]);
    let b = append(&mut db, vec![put("x", "two three four", 2)]);
    let latest = SearchSelector::One(Selector::Latest);
    let before = both(&db, a, "one", latest);
    let after = both(&db, b, "one", latest);
    assert_eq!(before.items[0].version, after.items[0].version);
    assert_eq!(
        before.items[0].score,
        SearchScore {
            numerator: 4,
            denominator: 8
        }
    );
    assert_eq!(
        after.items[0].score,
        SearchScore {
            numerator: 16,
            denominator: 26
        }
    );
}
