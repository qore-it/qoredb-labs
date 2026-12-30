use super::{
    geometry::class_of,
    history::History,
    oracle::Oracle,
    packing::Query,
    volume::{Gate, Home, Work},
};
use qoredb::{BranchVersion, Operation, Selector, VersionId};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub struct Extra(Vec<(Query<'static>, Option<BranchVersion>)>);

pub fn extra(h: &History) -> Extra {
    let mut checks = vec![];
    for key in ["r0/0001", "r2/0002", "not-recorded"] {
        let mut boundaries = BTreeSet::from([i64::MIN, i64::MAX]);
        let mut selectors = vec![
            Selector::Oldest,
            Selector::Exact(VersionId {
                transaction: 1,
                ordinal: 99,
            }),
        ];
        for event in h
            .main_feed
            .iter()
            .chain(&h.side_feed)
            .flat_map(|tx| &tx.events)
            .filter(|v| v.version.entity == key)
        {
            let time = event.version.event_time.unwrap();
            boundaries.extend([time - 1, time]);
            selectors.push(Selector::Exact(event.version.id));
        }
        selectors.extend(boundaries.into_iter().map(Selector::EventTime));
        for (side, tip) in [(false, &h.main), (true, &h.side)] {
            for pin in 0..=tip.sequence {
                let cut = h.store.branch_pin(&tip.branch, Some(pin)).unwrap();
                for &selector in &selectors {
                    let result = h.store.branch_point(&cut, key, selector).unwrap();
                    checks.push((
                        Query {
                            side,
                            pin,
                            key,
                            selector,
                        },
                        result,
                    ));
                }
            }
        }
    }
    Extra(checks)
}

#[derive(Default, Serialize, PartialEq, Eq, Debug)]
pub struct Counts {
    points: usize,
    missing: usize,
    inherited: usize,
    deletes: usize,
    restored: usize,
    ranges: usize,
    empty: usize,
    outcomes: usize,
    nonwrites: usize,
    changed_intents: usize,
    oldest: usize,
    exact: usize,
    event_time: usize,
    effective_differs: usize,
    direct_decisions: usize,
    takeover_if_last_unresolved: usize,
    takeover_with_direct_coverage: usize,
}

#[derive(Default, Serialize)]
pub struct Price {
    latest: Work,
    temporal: Work,
    retries: Work,
    pub largest_hit: usize,
    pub largest_miss: usize,
    pub largest_retry: usize,
}

pub fn verify(
    home: &Home,
    g: &Gate,
    oracle: &Oracle,
    extra: &Extra,
    hard: usize,
) -> (Counts, Price) {
    let mut cnt = Counts::default();
    let mut price = Price::default();
    let mut latest = BTreeMap::new();
    let mut ranges = BTreeMap::new();
    for (side, pin, key, want) in &oracle.points {
        let before = price.latest.reads;
        let q = Query {
            side: *side,
            pin: *pin,
            key,
            selector: Selector::Latest,
        };
        let v = home
            .finish(g, home.resolve(g, q, &mut price.latest).unwrap())
            .unwrap();
        assert_eq!(&v, want, "{key} side {side} @{pin}");
        let reads = price.latest.reads - before;
        cnt.points += 1;
        latest.insert(
            (*side, *pin, key.as_str()),
            v.as_ref().map(|r| r.version.id),
        );
        if let Some(v) = v {
            assert!(matches!(reads, 3 | 5));
            price.largest_hit = price.largest_hit.max(reads);
            cnt.inherited += usize::from(*side && v.origin == "main");
            cnt.restored += usize::from(matches!(v.version.operation, Operation::Restore { .. }));
            if v.version.operation.is_deleted() {
                cnt.deletes += 1;
            } else {
                ranges
                    .entry((*side, *pin))
                    .or_insert_with(BTreeMap::new)
                    .insert(key, v);
            }
        } else {
            cnt.missing += 1;
            assert!(matches!(reads, 1 | 3));
            price.largest_miss = price.largest_miss.max(reads);
        }
    }
    for (side, pin, expected) in &oracle.ranges {
        let rows = ranges.remove(&(*side, *pin)).unwrap_or_default();
        assert!(rows.values().eq(expected.iter()));
        for (a, b) in [("r0", "r9"), ("r2/0010", "r2/0022"), ("z", "zz")] {
            let within = |v: &&BranchVersion| (a..b).contains(&v.version.entity.as_str());
            let mut actual = rows.values().filter(within).peekable();
            cnt.empty += usize::from(actual.peek().is_none());
            assert!(actual.eq(expected.iter().filter(within)));
            cnt.ranges += 1;
        }
    }
    assert!(ranges.is_empty());
    for (q, want) in &extra.0 {
        let answer = home
            .finish(g, home.resolve(g, *q, &mut price.temporal).unwrap())
            .unwrap();
        assert_eq!(&answer, want);
        match q.selector {
            Selector::Oldest => cnt.oldest += 1,
            Selector::Exact(_) => cnt.exact += 1,
            Selector::EventTime(_) => {
                cnt.event_time += 1;
                if let Some(row) = answer {
                    cnt.effective_differs +=
                        usize::from(Some(row.version.id) != latest[&(q.side, q.pin, q.key)]);
                }
            }
            Selector::Latest => unreachable!(),
        }
    }
    let mut positions = BTreeSet::new();
    for (side, key, want) in &oracle.outcomes {
        let before = price.retries.reads;
        let v = home
            .finish(g, home.receipt(g, *side, key, &mut price.retries).unwrap())
            .unwrap();
        assert_eq!(v.as_ref().map(|(_, row)| row), want.as_ref());
        cnt.outcomes += 1;
        let reads = price.retries.reads - before;
        assert!(matches!(reads, 1 | 3));
        price.largest_retry = price.largest_retry.max(reads);
        if let Some((ordinal, row)) = v {
            assert!(positions.insert(ordinal));
            if !side && key == super::LAST {
                assert_eq!(ordinal, 52);
            }
            let (_, _, different) = oracle
                .changed
                .iter()
                .find(|(s, id, _)| s == side && id == key)
                .unwrap();
            assert_ne!(&row.intent, different);
            cnt.changed_intents += 1;
            cnt.nonwrites += usize::from(row.outcome.sequence.is_none());
        }
    }
    assert_eq!(positions, (1..=52).collect());
    cnt.direct_decisions = positions.len();
    let width = qoredb_goals::synthesis::resident::WIDTH;
    let next: BTreeSet<_> = (53..53 + width as u64).collect();
    let replay = |direct: &BTreeSet<u64>| {
        let outstanding = (1..=52)
            .filter(|p| !direct.contains(p))
            .collect::<BTreeSet<_>>();
        next.union(&outstanding).count()
    };
    cnt.takeover_with_direct_coverage = replay(&positions);
    assert!(positions.remove(&52));
    cnt.takeover_if_last_unresolved = replay(&positions);
    assert_eq!(
        (
            cnt.takeover_with_direct_coverage,
            cnt.takeover_if_last_unresolved
        ),
        (8, 9)
    );
    for w in [&price.latest, &price.temporal, &price.retries] {
        assert_eq!(w.reads, w.by_zone.iter().sum::<usize>());
        assert_eq!((w.by_zone[0], w.by_zone[hard]), (0, 0));
    }
    assert_eq!(price.retries.reads, price.retries.receipts);
    assert_eq!(
        (cnt.points, cnt.missing, cnt.ranges, cnt.empty),
        (6858, 4702, 162, 58)
    );
    assert_eq!(
        (cnt.outcomes, cnt.nonwrites, cnt.changed_intents),
        (74, 8, 52)
    );
    assert_eq!((cnt.inherited, cnt.deletes, cnt.restored), (400, 13, 7));
    assert!(cnt.effective_differs > 0);
    assert_eq!(class_of(0, hard) == 4, hard == 1);
    (cnt, price)
}

// Generate questions, not answers: each candidate is an actual miss
// against the ordinary main registry. Pass only the opaque key to Home.
pub fn negative_cover(h: &History, seed: u32, n: usize) -> Vec<String> {
    let mut keys = BTreeMap::new();
    for i in 0..100_000 {
        let key = format!("m/{i:05}");
        let slot = super::packing::bucket(&key, seed, n);
        keys.entry(slot).or_insert(key);
        if keys.len() == n {
            break;
        }
    }
    assert_eq!(keys.len(), n);
    assert!(keys.values().all(|k| h.store.outcome(k).unwrap().is_none()));
    keys.into_values().collect()
}

pub fn fresh_ids(home: &Home, g: &Gate, keys: &[String], hard: bool) -> serde_json::Value {
    let mut io = Work::default();
    let mut triples = 0;
    for k in keys {
        let before = io.reads;
        let private = home.receipt(g, false, k, &mut io).unwrap();
        assert!(home.finish(g, private).unwrap().is_none());
        let reads = io.reads - before;
        assert!(matches!(reads, 1 | 3));
        triples += usize::from(reads == 3);
    }
    assert_eq!(triples, if hard { 2 } else { 0 });
    assert_eq!(io.reads, keys.len() + 2 * triples);
    serde_json::json!({"ids":keys.len(),"three_reads":triples,"work":io})
}
