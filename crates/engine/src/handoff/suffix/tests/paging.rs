use crate::PageLimits;

use super::*;

fn version(transaction: u64, ordinal: u16) -> VersionId {
    VersionId {
        transaction,
        ordinal,
    }
}

type History = std::result::Result<crate::Page<crate::Version, u64>, Fault>;

fn refused(page: History) -> Fault {
    match page {
        Ok(_) => panic!("the page must be refused"),
        Err(fault) => fault,
    }
}

fn page(
    tail: &mut Tail,
    store: &Store,
    cut: Cut,
    key: &str,
    after: u64,
    limits: PageLimits,
) -> crate::Page<crate::Version, u64> {
    tail.history(store, cut, key, after, limits).unwrap()
}

#[test]
fn history_is_exact_over_the_base_and_the_suffix() {
    let (_dir, store, mut tail, base) = staged();
    let key = "version/0/3";
    let found = page(
        &mut tail,
        &store,
        cut(base, 10),
        key,
        0,
        PageLimits::default(),
    );
    assert_eq!(found.cut, cut(base, 10));
    assert_eq!(found.examined, 6);
    assert!(found.next.is_none());
    let ids: Vec<_> = found
        .items
        .iter()
        .map(|item| (item.id.transaction, item.id.ordinal))
        .collect();
    assert_eq!(
        ids,
        vec![(3, 5), (4, 5), (5, 5), (6, 5), (7, 5), (9, 5)],
        "the catalog ordinal stays distinct from the document id"
    );
    let times: Vec<_> = found.items.iter().map(|item| item.event_time).collect();
    assert_eq!(
        times,
        vec![Some(10), Some(20), Some(5), Some(30), Some(40), Some(30)]
    );
    assert_eq!(found.items[0].predecessor, None);
    for index in 1..found.items.len() {
        assert_eq!(
            found.items[index].predecessor,
            Some(found.items[index - 1].id)
        );
    }
    assert!(
        found
            .items
            .iter()
            .all(|item| item.entity == key && item.prior_live.is_none())
    );
    let document: VersionId =
        serde_json::from_str(found.items[4].operation.payload().unwrap()).unwrap();
    assert_eq!(document, version(5, 0));
}

#[test]
fn a_cursor_walks_the_durable_base_then_the_pending_positions() {
    let (_dir, store, mut tail, base) = staged();
    let key = "version/0/3";
    let mut after = 0;
    let mut seen = vec![];
    let mut prior = None;
    loop {
        let found = page(
            &mut tail,
            &store,
            cut(base, 10),
            key,
            after,
            PageLimits {
                rows: 1,
                ..PageLimits::default()
            },
        );
        for item in found.items {
            assert_eq!(item.predecessor, prior);
            prior = Some(item.id);
            seen.push(item.id.transaction);
        }
        match found.next {
            Some(next) => {
                assert!(next > after, "{next} must advance past {after}");
                after = next;
            }
            None => break,
        }
    }
    assert_eq!(seen, vec![3, 4, 5, 6, 7, 9]);

    let resumed = page(
        &mut tail,
        &store,
        cut(base, 10),
        key,
        5,
        PageLimits::default(),
    );
    let ids: Vec<_> = resumed
        .items
        .iter()
        .map(|item| item.id.transaction)
        .collect();
    assert_eq!(ids, vec![6, 7, 9]);
    assert_eq!(resumed.items[0].predecessor, Some(version(5, 5)));

    for after in [9, 10] {
        let empty = page(
            &mut tail,
            &store,
            cut(base, 10),
            key,
            after,
            PageLimits::default(),
        );
        assert!(empty.items.is_empty());
        assert!(empty.next.is_none());
    }
    assert_eq!(
        refused(tail.history(&store, cut(base, 10), key, 11, PageLimits::default())),
        Fault::Invalid
    );
}

#[test]
fn row_byte_and_examined_budgets_stop_with_an_exact_continuation() {
    let (_dir, store, mut tail, base) = staged();
    let key = "version/0/3";
    let full = page(
        &mut tail,
        &store,
        cut(base, 10),
        key,
        0,
        PageLimits::default(),
    );
    let single = crate::frame::canonical_size(&full.items[4]).unwrap();

    let found = page(
        &mut tail,
        &store,
        cut(base, 10),
        key,
        6,
        PageLimits {
            bytes: single,
            ..PageLimits::default()
        },
    );
    assert_eq!(found.items.len(), 1);
    assert_eq!(found.next, Some(7));

    let found = page(
        &mut tail,
        &store,
        cut(base, 10),
        key,
        6,
        PageLimits {
            examined: 1,
            ..PageLimits::default()
        },
    );
    assert_eq!(found.items.len(), 1);
    assert_eq!(found.examined, 1);
    assert_eq!(found.next, Some(7));

    let found = page(
        &mut tail,
        &store,
        cut(base, 10),
        key,
        6,
        PageLimits {
            rows: 2,
            ..PageLimits::default()
        },
    );
    assert_eq!(found.items.len(), 2);
    assert!(found.next.is_none());

    assert_eq!(
        refused(tail.history(
            &store,
            cut(base, 10),
            key,
            7,
            PageLimits {
                bytes: 1,
                ..PageLimits::default()
            },
        )),
        Fault::Limit
    );
    assert_eq!(
        refused(tail.history(
            &store,
            cut(base, 10),
            key,
            0,
            PageLimits {
                rows: 0,
                ..PageLimits::default()
            },
        )),
        Fault::Invalid
    );
}

#[test]
fn a_cut_at_or_below_the_base_delegates_to_the_authority() {
    let (_dir, store, mut tail, base) = staged();
    let key = "version/0/3";
    for sequence in [0, 1, base.sequence] {
        let logical = page(
            &mut tail,
            &store,
            cut(base, sequence),
            key,
            0,
            PageLimits::default(),
        );
        let durable = store
            .history(cut(base, sequence), key, 0, PageLimits::default())
            .unwrap();
        assert_eq!(logical.items, durable.items);
        assert_eq!(logical.next, durable.next);
        assert_eq!(logical.examined, durable.examined);
        assert_eq!(logical.decoded_bytes, durable.decoded_bytes);
    }
    assert_eq!((tail.hits, tail.examined), (0, 0));
}

#[test]
fn foreign_future_and_unindexed_cuts_are_refused_by_history_too() {
    let (_dir, store, mut tail, base) = staged();
    let key = "version/0/3";
    let mut flipped = base.store_id.0;
    flipped[0] ^= 1;
    let foreign = Cut {
        store_id: StoreId(flipped),
        sequence: base.sequence + 1,
    };
    assert_eq!(
        refused(tail.history(&store, foreign, key, 0, PageLimits::default())),
        Fault::Scope
    );
    let beyond = tail.base.sequence + tail.rows.len() as u64 + 1;
    assert_eq!(
        refused(tail.history(&store, cut(base, beyond), key, 0, PageLimits::default())),
        Fault::Scope
    );
    assert_eq!(
        refused(tail.history(&store, base, "", 0, PageLimits::default())),
        Fault::Invalid
    );

    let row = tail.rows.get_mut(2).unwrap();
    let index = row
        .mutations
        .iter()
        .position(|entry| entry.entity == key)
        .unwrap();
    row.mutations[index] = put(key, Some(30), &json(&version(5, 0)));
    assert_eq!(
        refused(tail.history(&store, cut(base, 10), key, 0, PageLimits::default())),
        Fault::Corrupt
    );
    let older = page(
        &mut tail,
        &store,
        cut(base, 8),
        key,
        0,
        PageLimits::default(),
    );
    assert_eq!(older.items.len(), 5);
}
