use qoredb::{Cut, Operation, PageLimits, Selector, Store, Transaction, Version, VersionId};

pub(super) fn words() -> Vec<String> {
    fn extend(prefix: &mut String, result: &mut Vec<String>) {
        if prefix.contains('X') {
            result.push(prefix.clone());
        }
        for id in "ABCDX".chars() {
            if !prefix.contains(id) {
                prefix.push(id);
                extend(prefix, result);
                prefix.pop();
            }
        }
    }
    let mut result = vec![];
    extend(&mut String::new(), &mut result);
    result
}

fn expected(word: &str, key: &str) -> Vec<Version> {
    let mut prior = None;
    let mut history = vec![];
    for (offset, id) in std::iter::once('S').chain(word.chars()).enumerate() {
        if (key == "R" && "AB".contains(id)) || (key == "L" && "CD".contains(id)) {
            continue;
        }
        let at = match id {
            'S' => 0,
            'A' | 'C' => 30,
            'B' | 'D' => 10,
            'X' => 20,
            _ => unreachable!(),
        };
        let operation = match id {
            'X' => Operation::Delete {
                reason: "basis-x".into(),
            },
            'S' => Operation::Put {
                payload: key.into(),
            },
            _ => Operation::Put {
                payload: id.to_string(),
            },
        };
        let version = VersionId {
            transaction: offset as u64 + 1,
            ordinal: u16::from(key == "R" && matches!(id, 'S' | 'X')),
        };
        history.push(Version {
            id: version,
            entity: key.into(),
            event_time: Some(at),
            predecessor: prior,
            prior_live: if id == 'X' { prior } else { None },
            operation,
        });
        prior = Some(version);
    }
    history
}

fn verify_key(store: &Store, cut: Cut, key: &str, versions: &[Version]) {
    let page = store.history(cut, key, 0, PageLimits::default()).unwrap();
    assert_eq!(page.cut, cut);
    assert_eq!(page.items, versions);
    assert!(page.next.is_none());
    let point = |selector| store.point(cut, key, selector).unwrap();
    let latest = versions.last().unwrap();
    assert_eq!(point(Selector::Latest).as_ref(), Some(latest));
    assert_eq!(point(Selector::Oldest).as_ref(), versions.first());
    for v in versions {
        assert_eq!(point(Selector::Exact(v.id)).as_ref(), Some(v));
    }
    for transaction in [0, cut.sequence + 1] {
        assert_eq!(
            point(Selector::Exact(VersionId {
                transaction,
                ordinal: 0
            })),
            None
        );
    }
    for time in [-1, 0, 9, 10, 19, 20, 25, 29, 30, 40] {
        let want = versions
            .iter()
            .filter(|v| v.event_time.unwrap() <= time)
            .max_by_key(|v| (v.event_time, v.id.transaction));
        assert_eq!(point(Selector::EventTime(time)).as_ref(), want);
    }
    let content = store.deleted_content(cut, key).unwrap();
    if latest.operation.is_deleted() {
        assert_eq!(
            content,
            Some((latest.clone(), Some(versions[versions.len() - 2].clone())))
        );
    } else {
        assert!(content.is_none());
    }
}

pub(super) fn check(store: &Store, cut: Cut, word: &str) -> Vec<Transaction> {
    assert_eq!(cut.sequence as usize, word.len() + 1);
    let mut events = vec![];
    let mut live = vec![];
    for key in ["L", "R"] {
        let versions = expected(word, key);
        verify_key(store, cut, key, &versions);
        let latest = versions.last().unwrap();
        if !latest.operation.is_deleted() {
            live.push(latest.clone());
        }
        events.extend(versions);
    }
    let range = store.range(cut, None, PageLimits::default()).unwrap();
    assert_eq!(range.cut, cut);
    assert_eq!(range.items, live);
    assert!(range.next.is_none());
    assert!(
        store
            .point(cut, "missing", Selector::Latest)
            .unwrap()
            .is_none()
    );
    let limits = PageLimits {
        rows: 2,
        ..PageLimits::default()
    };
    let mut feed = vec![];
    let mut cursor = 0;
    loop {
        let page = store.feed(cut, cursor, limits).unwrap();
        assert_eq!(page.cut, cut);
        assert!(page.items.len() <= limits.rows);
        feed.extend(page.items);
        assert!(feed.len() <= cut.sequence as usize);
        let Some(next) = page.next else { break };
        assert!(next > cursor && next <= cut.sequence);
        assert_eq!(next, feed.last().unwrap().sequence);
        cursor = next;
    }
    assert_eq!(feed.len(), cut.sequence as usize);
    for (i, (tx, id)) in feed
        .iter()
        .zip(std::iter::once('S').chain(word.chars()))
        .enumerate()
    {
        assert_eq!(tx.store_id, cut.store_id);
        assert_eq!(tx.sequence, i as u64 + 1);
        assert_eq!(tx.request_id, id.to_string());
        let expected_events: Vec<_> = events
            .iter()
            .filter(|v| v.id.transaction == tx.sequence)
            .cloned()
            .collect();
        assert_eq!(tx.events, expected_events);
    }
    feed
}
