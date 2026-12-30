//! Oracle probes from public ordinary APIs on the reopened fixture.
use super::fixture::{self, Decision};
use super::history::{self, History};
use qoredb::{BranchCut, BranchVersion, PageLimits, Selector, Store};
use std::collections::{BTreeMap, BTreeSet};

const MISSING: &str = "not-recorded";

pub(super) struct Oracle {
    pub points: Vec<(bool, u64, String, Option<BranchVersion>)>,
    pub outcomes: Vec<(bool, String, Option<Decision>)>,
    pub ranges: Vec<(bool, u64, Vec<BranchVersion>)>,
    pub changed: Vec<(bool, String, String)>,
}

fn entities(h: &History) -> BTreeSet<String> {
    let mut keys: BTreeSet<String> = h
        .main_feed
        .iter()
        .chain(&h.side_feed)
        .flat_map(|tx| &tx.events)
        .map(|e| e.version.entity.clone())
        .collect();
    assert!(keys.insert(MISSING.into()));
    keys
}

fn requests(h: &History) -> BTreeSet<String> {
    let mut ids: BTreeSet<String> = h
        .main_items
        .iter()
        .chain(&h.side_items)
        .map(|i| i.id.clone())
        .collect();
    assert!(ids.insert(MISSING.into()));
    ids
}

fn range(s: &Store, cut: &BranchCut) -> Vec<BranchVersion> {
    let limits = PageLimits {
        rows: 7,
        ..Default::default()
    };
    let (mut out, mut after, mut pages) = (Vec::new(), None, 0usize);
    loop {
        let page = s.branch_range(cut, after.as_deref(), limits).unwrap();
        assert_eq!(page.cut, *cut);
        assert!(page.items.len() <= limits.rows);
        if let Some(next) = &page.next {
            // A tombstone can advance the cursor without producing a row.
            assert!(page.items.last().is_none_or(|v| v.version.entity <= *next));
            assert!(after.as_deref().is_none_or(|a| a < next.as_str()));
        }
        out.extend(page.items);
        pages += 1;
        match page.next {
            Some(next) => after = Some(next),
            None => break,
        }
    }
    assert!(pages > 0);
    assert!(
        out.windows(2)
            .all(|w| w[0].version.entity.as_str() < w[1].version.entity.as_str())
    );
    assert!(out.iter().all(|v| !v.version.operation.is_deleted()));
    out
}

fn fold(s: &Store, cut: &BranchCut) -> Vec<BranchVersion> {
    let limits = PageLimits {
        rows: 3,
        ..Default::default()
    };
    let (mut latest, mut last_order) = (BTreeMap::new(), None);
    let (mut after, mut seqs) = (0u64, Vec::new());
    loop {
        let page = s.branch_feed(cut, after, limits).unwrap();
        assert_eq!(page.cut, *cut);
        assert!(page.items.len() <= limits.rows);
        if let Some(next) = page.next {
            assert_eq!(page.items.last().map(|tx| tx.sequence), Some(next));
            assert!(next > after);
        }
        for tx in page.items {
            assert!(last_order.is_none_or(|o| o < tx.order));
            last_order = Some(tx.order);
            assert_eq!(tx.sequence, seqs.last().copied().unwrap_or(0) + 1);
            for event in &tx.events {
                latest.insert(event.version.entity.clone(), event.clone());
            }
            after = tx.sequence;
            seqs.push(tx.sequence);
        }
        match page.next {
            Some(next) => assert_eq!(next, after),
            None => break,
        }
    }
    assert_eq!(seqs, (1..=cut.sequence).collect::<Vec<_>>());
    latest
        .into_values()
        .filter(|v| !v.version.operation.is_deleted())
        .collect()
}

fn outcomes(h: &History, ids: &BTreeSet<String>) -> Vec<(bool, String, Option<Decision>)> {
    let main: BTreeMap<&str, &history::Item> =
        h.main_items.iter().map(|i| (i.id.as_str(), i)).collect();
    let side: BTreeMap<&str, &history::Item> =
        h.side_items.iter().map(|i| (i.id.as_str(), i)).collect();
    let mut out = Vec::new();
    for side_flag in [false, true] {
        let (tip, items) = if side_flag {
            (&h.side, &side)
        } else {
            (&h.main, &main)
        };
        for id in ids {
            let decision = if side_flag {
                h.store.branch_outcome(&tip.branch, id).unwrap().map(|b| {
                    assert_eq!(
                        (b.branch.as_str(), b.branch_id),
                        (tip.branch.as_str(), tip.branch_id)
                    );
                    let item = items.get(id.as_str()).expect("side receipt item");
                    Decision {
                        outcome: b.outcome,
                        order: Some(b.order),
                        intent: fixture::intent(tip, item.base, &item.request),
                    }
                })
            } else {
                h.store.outcome(id).unwrap().map(|outcome| {
                    let item = items.get(id.as_str()).expect("main receipt item");
                    Decision {
                        outcome,
                        order: None,
                        intent: fixture::intent(tip, item.base, &item.request),
                    }
                })
            };
            out.push((side_flag, id.clone(), decision));
        }
    }
    out
}

fn changed(h: &History) -> Vec<(bool, String, String)> {
    let mut out = Vec::new();
    for (side, tip, items) in [
        (false, &h.main, &h.main_items),
        (true, &h.side, &h.side_items),
    ] {
        let mut rows: Vec<_> = items
            .iter()
            .map(|item| {
                let modified = history::changed_intent(item.request.clone());
                (
                    side,
                    item.id.clone(),
                    fixture::intent(tip, item.base, &modified),
                )
            })
            .collect();
        rows.sort();
        out.extend(rows);
    }
    out
}

pub(super) fn collect(h: &History) -> Oracle {
    let (keys, ids) = (entities(h), requests(h));
    let mut cuts = Vec::new();
    for (side, tip) in [(false, &h.main), (true, &h.side)] {
        for seq in 0..=tip.sequence {
            let pin = h.store.branch_pin(&tip.branch, Some(seq)).unwrap();
            assert_eq!((pin.sequence, pin.branch_id), (seq, tip.branch_id));
            cuts.push((side, pin));
        }
    }
    assert_eq!(cuts.len() as u64, h.main.sequence + h.side.sequence + 2);
    let (mut points, mut deleted, mut inherited) = (Vec::new(), 0usize, 0usize);
    for (side, pin) in &cuts {
        for key in &keys {
            let point = h.store.branch_point(pin, key, Selector::Latest).unwrap();
            if let Some(v) = &point {
                deleted += usize::from(v.version.operation.is_deleted());
                inherited += usize::from(v.origin_id != pin.branch_id);
            }
            points.push((*side, pin.sequence, key.clone(), point));
        }
    }
    assert_eq!(points.len(), cuts.len() * keys.len());
    assert!(deleted > 0 && inherited > 0);
    let mut ranges = Vec::with_capacity(cuts.len());
    for (side, pin) in &cuts {
        let page = range(&h.store, pin);
        assert_eq!(page, fold(&h.store, pin));
        ranges.push((*side, pin.sequence, page));
    }
    let outcomes = outcomes(h, &ids);
    let changed = changed(h);
    assert_eq!(outcomes.len(), 2 * ids.len());
    assert_eq!(changed.len(), h.main_items.len() + h.side_items.len());
    assert_eq!(ranges.len(), cuts.len());
    assert!(ranges.iter().any(|(_, _, rows)| !rows.is_empty()));
    Oracle {
        points,
        outcomes,
        ranges,
        changed,
    }
}
