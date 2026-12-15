#[path = "temporal_ranges/replay.rs"]
mod replay;

use qoredb::{
    BranchCut, Condition, Conflict, Error, PageLimits, RangeKind, RangeQuery, RangeSelector,
    Selector, TransactionStatus, VersionId, range_cursor_sequence,
};
use replay::{Scenario, put, sample};
use std::collections::BTreeSet;

fn query(selector: RangeSelector) -> RangeQuery {
    RangeQuery {
        selector,
        ..RangeQuery::default()
    }
}

fn exact(transaction: u64, ordinal: u16) -> RangeSelector {
    RangeSelector::One(Selector::Exact(VersionId {
        transaction,
        ordinal,
    }))
}

fn check(s: &Scenario, cut: &BranchCut, q: &RangeQuery, limits: PageLimits) -> (usize, usize) {
    let mut actual = vec![];
    let mut cursors = BTreeSet::new();
    let mut cursor = None;
    let mut empty = 0;
    for n in 1..=64 {
        let page = s.db.query_range(cut, q, cursor.as_deref(), limits).unwrap();
        assert_eq!(&page.cut, cut);
        assert!(page.items.len() <= limits.rows && page.examined <= limits.examined);
        assert!(page.items.len() <= page.examined);
        let bytes: usize = page
            .items
            .iter()
            .map(|v| serde_json::to_vec(v).unwrap().len())
            .sum();
        assert!(bytes <= limits.bytes && page.decoded_bytes <= 64 * 1024 * 1024);
        if page.items.is_empty() && page.next.is_some() {
            empty += 1;
        }
        actual.extend(page.items);
        let Some(next) = page.next else {
            assert_eq!(actual, s.expected(cut, q), "{cut:?} {q:?}");
            return (n, empty);
        };
        assert!(page.examined > 0 && cursors.insert(next.clone()));
        assert_eq!(range_cursor_sequence(&next).unwrap(), cut.sequence);
        cursor = Some(next);
    }
    panic!("cursor did not terminate: {cut:?} {q:?}")
}

#[test]
fn state_and_change_pages_match_replay_including_every_origin_and_predecessor() {
    use RangeSelector::{All, EventChanges, One, RecordedChanges};
    let s = sample();
    let mut queries = vec![
        query(One(Selector::Latest)),
        query(One(Selector::Oldest)),
        query(exact(7, 0)),
        query(exact(9, 0)),
        query(exact(9, 1)),
        query(exact(9, 2)),
        query(One(Selector::EventTime(10))),
        query(One(Selector::EventTime(20))),
        query(All),
        query(RecordedChanges { start: 4, end: 11 }),
        query(EventChanges { start: 1, end: 11 }),
        query(EventChanges { start: -10, end: 1 }),
        query(EventChanges { start: 3, end: 21 }),
        RangeQuery {
            start: Some("b".into()),
            end: Some("e".into()),
            ..query(All)
        },
        RangeQuery {
            prefix: Some("a".into()),
            ..query(All)
        },
    ];
    for text in ["alpha", "Alpha", "removed"] {
        queries.push(RangeQuery {
            contains: Some(text.into()),
            ..query(All)
        });
    }
    for kind in [
        RangeKind::Delete,
        RangeKind::Put,
        RangeKind::Restore,
        RangeKind::Live,
        RangeKind::Any,
    ] {
        for selector in [All, One(Selector::Latest), One(Selector::EventTime(10))] {
            queries.push(RangeQuery {
                kind: Some(kind),
                ..query(selector)
            });
        }
    }
    let tiny = PageLimits {
        rows: 1,
        examined: 1,
        ..PageLimits::default()
    };
    for (branch, at) in [
        ("main", 10),
        ("left", 8),
        ("right", 8),
        ("leaf", 9),
        ("leaf", 5),
    ] {
        let cut = s.pin(branch, at);
        for q in &queries {
            check(&s, &cut, q, PageLimits::default());
            check(&s, &cut, q, tiny);
        }
    }
    let deletions = RangeQuery {
        kind: Some(RangeKind::Delete),
        ..query(All)
    };
    let (pages, empty) = check(&s, &s.pin("main", 10), &deletions, tiny);
    assert!(pages > 8 && empty > 0);
}

#[test]
fn byte_budgets_and_continuations_hold_across_growth_but_not_changed_queries() {
    let mut s = sample();
    let cut = s.pin("main", 10);
    let q = RangeQuery {
        start: Some("a".into()),
        end: Some("z".into()),
        ..query(RangeSelector::All)
    };
    let limits = PageLimits::default();
    assert!(matches!(
        s.db.query_range(&cut, &q, None, PageLimits { bytes: 1, ..limits }),
        Err(Error::Limit(_))
    ));
    assert!(
        check(
            &s,
            &cut,
            &q,
            PageLimits {
                bytes: 512,
                ..limits
            }
        )
        .0 > 2
    );
    let first =
        s.db.query_range(&cut, &q, None, PageLimits { rows: 3, ..limits })
            .unwrap();
    let token = first.next.unwrap();
    s.write("main", vec![put("l", Some(1), "late")]);
    let next = s.db.query_range(&cut, &q, Some(&token), limits).unwrap();
    assert!(next.next.is_none());
    let mut items = first.items;
    items.extend(next.items);
    assert_eq!(items, s.expected(&cut, &q));
    let earlier =
        s.db.query_range(&s.pin("main", 6), &q, None, limits)
            .unwrap();
    assert_eq!(
        (earlier.items.len(), earlier.examined, earlier.skipped),
        (7, 7, 6)
    );
    for changed in [
        RangeQuery {
            kind: Some(RangeKind::Delete),
            ..q.clone()
        },
        RangeQuery {
            contains: Some("alpha".into()),
            ..q.clone()
        },
        RangeQuery {
            selector: RangeSelector::RecordedChanges { start: 1, end: 12 },
            ..q.clone()
        },
        RangeQuery {
            end: None,
            ..q.clone()
        },
    ] {
        assert!(matches!(
            s.db.query_range(&cut, &changed, Some(&token), limits),
            Err(Error::Invalid(_))
        ));
    }
    for other in [s.pin("main", 11), sample().pin("main", 10)] {
        assert!(matches!(
            s.db.query_range(&other, &q, Some(&token), limits),
            Err(Error::Invalid(_))
        ));
    }
    let mut altered = token.clone();
    let last = altered.pop().unwrap();
    altered.push(if last == '0' { '1' } else { '0' });
    for raw in ["r1", "r1.10.xyz", &altered, &"x".repeat(4097)] {
        assert!(matches!(
            s.db.query_range(&cut, &q, Some(raw), limits),
            Err(Error::Invalid(_))
        ));
    }
}

#[test]
fn co_written_keys_charge_one_frame_and_recheck_each_ordinal() {
    let mut s = sample();
    let values = (100..164)
        .map(|i| put(&format!("group/{i}"), Some(10), &"x".repeat(32768)))
        .collect();
    s.write("main", values);
    let cut = s.pin("main", 12);
    let limits = PageLimits::default();
    let bytes =
        s.db.feed(s.db.pin(None).unwrap(), 11, limits)
            .unwrap()
            .decoded_bytes;
    assert!(bytes * 64 > 64 * 1024 * 1024);
    let q = RangeQuery {
        prefix: Some("group/".into()),
        ..query(RangeSelector::One(Selector::EventTime(10)))
    };
    let page = s.db.query_range(&cut, &q, None, limits).unwrap();
    assert_eq!(page.items, s.expected(&cut, &q));
    assert_eq!(page.decoded_bytes, bytes);
    assert_eq!(page.examined, 64);
    assert_eq!(page.next, None);
    let filtered = RangeQuery {
        contains: Some("absent".into()),
        ..q
    };
    let page = s.db.query_range(&cut, &filtered, None, limits).unwrap();
    assert!(page.items.is_empty() && page.next.is_none());
    assert_eq!(page.decoded_bytes, bytes);
}

#[test]
fn empty_filtered_intervals_and_prefixes_still_protect_against_phantoms() {
    let mut s = sample();
    let interval = RangeQuery {
        start: Some("b".into()),
        end: Some("e".into()),
        ..RangeQuery::default()
    };
    let prefix = RangeQuery {
        prefix: Some("z".into()),
        ..RangeQuery::default()
    };
    for (name, base, from, to, key) in [
        ("interval", interval, "b", "e", "c1"),
        ("prefix", prefix, "z", "{", "zz"),
    ] {
        let mut tx = s.db.begin_transaction(name).unwrap();
        let filtered = RangeQuery {
            contains: Some("absent-payload".into()),
            kind: Some(RangeKind::Put),
            ..base
        };
        let page = tx
            .query_range(&s.db, &filtered, None, PageLimits::default())
            .unwrap();
        assert!(page.items.is_empty() && page.next.is_none());
        assert_eq!(
            tx.request().conditions,
            [Condition::Range {
                start: from.into(),
                end: to.into()
            }]
        );
        s.write("main", vec![put(key, Some(2), "appears")]);
        let outcome = tx.commit(&mut s.db).unwrap();
        assert_eq!(outcome.status, TransactionStatus::Conflict);
        assert_eq!(outcome.conflict, Some(Conflict::Condition { index: 0 }));
    }
}
