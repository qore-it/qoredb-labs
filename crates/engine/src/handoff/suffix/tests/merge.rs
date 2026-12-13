use crate::Selector;

use super::*;

fn version(transaction: u64, ordinal: u16) -> VersionId {
    VersionId {
        transaction,
        ordinal,
    }
}

#[test]
fn latest_and_oldest_merge_the_durable_base_and_the_pending_suffix() {
    let (_dir, store, mut tail, base) = staged();
    let key = "version/0/3";

    measure(&mut tail);
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 6), key, Selector::Latest),
        Ok(Some(version(4, 0)))
    );
    assert_eq!((tail.hits, tail.examined), (0, 0));

    measure(&mut tail);
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 7), key, Selector::Latest),
        Ok(Some(version(5, 0)))
    );
    assert_eq!((tail.hits, tail.examined), (1, 1));

    measure(&mut tail);
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 8), key, Selector::Latest),
        Ok(Some(version(5, 0)))
    );
    assert_eq!((tail.hits, tail.examined), (1, 2));

    measure(&mut tail);
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 9), key, Selector::Latest),
        Ok(Some(version(7, 0)))
    );
    assert_eq!((tail.hits, tail.examined), (1, 1));

    measure(&mut tail);
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 10), key, Selector::Latest),
        Ok(Some(version(7, 0)))
    );
    assert_eq!((tail.hits, tail.examined), (1, 2));

    measure(&mut tail);
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 10), key, Selector::Oldest),
        Ok(Some(version(1, 0)))
    );
    assert_eq!((tail.hits, tail.examined), (0, 0));

    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 4), key, Selector::Latest),
        Ok(Some(version(2, 0)))
    );
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 4), key, Selector::Oldest),
        Ok(Some(version(1, 0)))
    );
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 0), key, Selector::Latest),
        Ok(None)
    );
}

#[test]
fn a_pending_position_is_invisible_before_its_cut_and_to_earlier_versions() {
    let (_dir, store, mut tail, base) = staged();
    let key = "version/0/9";

    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 9), key, Selector::Latest),
        Ok(None)
    );
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 9), key, Selector::Oldest),
        Ok(None)
    );
    measure(&mut tail);
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 10), key, Selector::Latest),
        Ok(Some(version(8, 0)))
    );
    assert_eq!((tail.hits, tail.examined), (1, 1));
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 10), key, Selector::Oldest),
        Ok(Some(version(8, 0)))
    );

    let root = tail
        .at::<State>(&store, cut(base, 10), ROOT, Selector::Latest)
        .unwrap()
        .unwrap();
    assert_eq!(root.pin.checkpoint, 10);
    assert_eq!(root.pin.group, 8);
}

#[test]
fn effective_time_selection_prefers_a_later_position_on_a_tie() {
    let (_dir, store, mut tail, base) = staged();
    let key = "version/0/3";

    measure(&mut tail);
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 10), key, Selector::EventTime(30)),
        Ok(Some(version(7, 0)))
    );
    assert_eq!((tail.hits, tail.examined), (1, 4));

    measure(&mut tail);
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 10), key, Selector::EventTime(25)),
        Ok(Some(version(2, 0)))
    );
    assert_eq!((tail.hits, tail.examined), (0, 4));

    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 10), key, Selector::EventTime(45)),
        Ok(Some(version(5, 0)))
    );
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 10), key, Selector::EventTime(9)),
        Ok(Some(version(3, 0)))
    );
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 7), key, Selector::EventTime(45)),
        Ok(Some(version(5, 0)))
    );

    measure(&mut tail);
    assert_eq!(
        tail.at::<VersionId>(
            &store,
            cut(base, 10),
            "version/0/9",
            Selector::EventTime(50)
        ),
        Ok(Some(version(8, 0)))
    );
    assert_eq!((tail.hits, tail.examined), (1, 4));
    assert_eq!(
        tail.at::<VersionId>(
            &store,
            cut(base, 10),
            "version/0/9",
            Selector::EventTime(49)
        ),
        Ok(None)
    );
}

#[test]
fn exact_selection_requests_one_catalog_position_and_never_serves_a_foreign_one() {
    let (_dir, store, mut tail, base) = staged();
    let key = "version/0/3";
    let index = ordinal(&tail.rows[2], key);
    assert_eq!(index, 5);

    assert_eq!(
        tail.at::<VersionId>(
            &store,
            cut(base, 10),
            key,
            Selector::Exact(version(4, index))
        ),
        Ok(Some(version(2, 0)))
    );
    measure(&mut tail);
    assert_eq!(
        tail.at::<VersionId>(
            &store,
            cut(base, 10),
            key,
            Selector::Exact(version(9, index))
        ),
        Ok(Some(version(7, 0)))
    );
    assert_eq!((tail.hits, tail.examined), (1, 1));

    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 10), key, Selector::Exact(version(9, 4))),
        Ok(None)
    );
    assert_eq!(
        tail.at::<VersionId>(
            &store,
            cut(base, 10),
            key,
            Selector::Exact(version(8, index))
        ),
        Ok(None)
    );
    assert_eq!(
        tail.at::<VersionId>(
            &store,
            cut(base, 10),
            key,
            Selector::Exact(version(10, index))
        ),
        Ok(None)
    );
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 10), key, Selector::Exact(version(11, 0))),
        Ok(None)
    );
    assert_eq!(
        tail.at::<u64>(&store, cut(base, 10), ROOT, Selector::Latest),
        Err(Fault::Corrupt)
    );
}

#[test]
fn a_cut_belonging_elsewhere_or_beyond_the_suffix_is_refused() {
    let (_dir, store, mut tail, base) = staged();
    let key = "version/0/3";
    let mut flipped = base.store_id.0;
    flipped[0] ^= 1;
    let foreign = Cut {
        store_id: StoreId(flipped),
        sequence: base.sequence + 1,
    };
    assert_eq!(
        tail.at::<VersionId>(&store, foreign, key, Selector::Latest),
        Err(Fault::Scope)
    );
    let beyond = tail.base.sequence + tail.rows.len() as u64 + 1;
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, beyond), key, Selector::Latest),
        Err(Fault::Scope)
    );
    assert_eq!(
        tail.at::<VersionId>(&store, base, "", Selector::Latest),
        Err(Fault::Invalid)
    );
}

#[test]
fn a_pending_index_naming_another_slot_is_never_served() {
    let (_dir, store, mut tail, base) = staged();
    let key = "version/0/3";
    let row = tail.rows.get_mut(2).unwrap();
    let index = row
        .mutations
        .iter()
        .position(|entry| entry.entity == key)
        .unwrap();
    row.mutations[index] = put(key, Some(30), &json(&version(5, 0)));

    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 8), key, Selector::Latest),
        Ok(Some(version(5, 0)))
    );
    assert_eq!(
        tail.at::<VersionId>(&store, cut(base, 10), key, Selector::Latest),
        Err(Fault::Corrupt)
    );
}
