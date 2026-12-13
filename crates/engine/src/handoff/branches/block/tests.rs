use std::collections::BTreeSet;

use super::super::{Document, Edit, Plan};
use super::{Block, Layers, tokenize};
use crate::VersionId;

mod plans;

fn vid(n: u64) -> VersionId {
    VersionId {
        transaction: n,
        ordinal: 0,
    }
}

fn put(key: u8, n: u64, text: &str) -> Document {
    Document {
        key,
        id: vid(n),
        previous: None,
        time: n as i64,
        edit: Edit::Put(text.into()),
    }
}

fn restore(key: u8, n: u64, text: &str) -> Document {
    Document {
        key,
        id: vid(n),
        previous: Some(vid(n - 1)),
        time: n as i64,
        edit: Edit::Restore(text.into()),
    }
}

fn delete(key: u8, n: u64) -> Document {
    Document {
        key,
        id: vid(n),
        previous: Some(vid(n - 1)),
        time: n as i64,
        edit: Edit::Delete("removed".into()),
    }
}

fn indexed(key: u8, n: u64, edit: Edit) -> Document {
    Document {
        key,
        id: vid(n),
        previous: None,
        time: n as i64,
        edit,
    }
}

fn terms(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

fn hidden(items: &[u8]) -> BTreeSet<u8> {
    items.iter().copied().collect()
}

fn assert_cache(block: &Block) {
    let mut live = 0u64;
    let mut length = 0u64;
    for meta in block.docs.values() {
        if let Some(len) = meta.length {
            live += 1;
            length += u64::from(len);
        }
    }
    assert_eq!(block.live, live, "cached live count");
    assert_eq!(block.length, length, "cached total length");
    let mut postings = 0usize;
    for (term, list) in &block.terms {
        assert!(!list.is_empty(), "empty postings for {term}");
        for (index, &(key, freq)) in list.iter().enumerate() {
            if index > 0 {
                assert!(list[index - 1].0 < key, "postings sorted by key");
            }
            assert!(freq > 0, "posting frequency is positive");
            let meta = block.docs.get(&key).expect("posting key has metadata");
            assert!(meta.length.is_some(), "posting only for a live key");
            postings += 1;
        }
    }
    assert_eq!(block.posting_count(), postings);
    assert_eq!(block.rows(), block.docs.len());
}

fn route(layers: &Layers, plan: Plan, updates: &[Document], heat: u64) -> (bool, Layers) {
    let (full, block) = layers.update(plan, updates, heat).expect("index update");
    assert_cache(&block);
    if full {
        (
            true,
            Layers {
                base: block,
                delta: Block::default(),
            },
        )
    } else {
        if block.rows() > 0 {
            assert_eq!(block.tile, layers.base.tile, "override keeps the base tile");
        }
        (
            false,
            Layers {
                base: layers.base.clone(),
                delta: block,
            },
        )
    }
}

fn stats(layers: &Layers) -> (u64, u64) {
    let (n, l, _) = layers.matching(&BTreeSet::new(), &BTreeSet::new());
    (n, l)
}

fn stats_hidden(layers: &Layers, masked: &[u8]) -> (u64, u64) {
    let (n, l, _) = layers.matching(&BTreeSet::new(), &hidden(masked));
    (n, l)
}

fn recount(layers: &Layers, masked: &[u8]) -> (u64, u64) {
    let mask = hidden(masked);
    let mut n = 0u64;
    let mut l = 0u64;
    for (key, meta) in layers.entries() {
        if mask.contains(&key) {
            continue;
        }
        if let Some(len) = meta.length {
            n += 1;
            l += u64::from(len);
        }
    }
    (n, l)
}

fn hits(layers: &Layers, wanted: &[&str], masked: &[u8]) -> Vec<(u8, Option<u32>, u32)> {
    let (_, _, matches) = layers.matching(&terms(wanted), &hidden(masked));
    matches
        .into_iter()
        .map(|(key, meta, freq)| (key, meta.length, freq))
        .collect()
}

fn seed() -> Layers {
    let (full, layers) = route(
        &Layers::default(),
        Plan::Delta,
        &[put(0, 1, "red"), put(1, 2, "red red ash ash")],
        0,
    );
    assert!(full, "the first update adopts a block");
    layers
}

#[test]
fn tokenize_folds_case_and_ascii_whitespace() {
    assert_eq!(
        tokenize("Red  red\tash\nAsh"),
        vec!["red", "red", "ash", "ash"]
    );
    assert!(tokenize("   \t\n").is_empty());
    assert_eq!(tokenize("Café"), vec!["café"]);
}

#[test]
fn first_update_adopts_a_complete_block() {
    let (full, base) = route(
        &Layers::default(),
        Plan::Delta,
        &[put(0, 1, "red"), put(1, 2, "red red ash ash")],
        0,
    );
    assert!(full, "no base means adopt a full block");
    assert_eq!(base.base.rows(), 2);
    assert_eq!(base.base.posting_count(), 3);
    assert_eq!(base.delta, Block::default());
    assert_eq!(stats(&base), (2, 5));
    assert_eq!(
        hits(&base, &["red"], &[]),
        vec![(0, Some(1), 1), (1, Some(4), 2)]
    );
    assert_eq!(hits(&base, &["ash"], &[]), vec![(1, Some(4), 2)]);
    // Conjunction sums the frequencies of distinct terms.
    assert_eq!(hits(&base, &["red", "ash"], &[]), vec![(1, Some(4), 4)]);
    assert_eq!(base.base.terms["red"], vec![(0, 1), (1, 2)]);
    assert_eq!(base.base.terms["ash"], vec![(1, 2)]);
}

#[test]
fn delta_keeps_a_sparse_override_and_the_shared_base() {
    let layers = seed();
    let base_before = layers.base.clone();
    let (full, next) = route(&layers, Plan::Delta, &[put(0, 3, "ash")], 2);
    assert!(!full, "Delta never materialises a base");
    assert_eq!(next.base, base_before, "base link is reused unchanged");
    assert_eq!(next.delta.rows(), 1, "only the affected key is overridden");
    assert_eq!(next.delta.posting_count(), 1);
    assert_eq!(next.delta.terms.keys().collect::<Vec<_>>(), vec!["ash"]);
    assert_eq!(next.delta.terms["ash"], vec![(0, 1)]);
    // The base still holds the superseded posting; the override masks it.
    assert_eq!(next.base.terms["red"], vec![(0, 1), (1, 2)]);
    assert_eq!(hits(&next, &["red"], &[]), vec![(1, Some(4), 2)]);
    assert_eq!(
        hits(&next, &["ash"], &[]),
        vec![(0, Some(1), 1), (1, Some(4), 2)]
    );
    assert_eq!(stats(&next), (2, 5));
}

#[test]
fn caches_reconcile_across_route_changes() {
    let mut layers = Layers::default();
    let check = |layers: &Layers, masked: &[u8]| {
        assert_eq!(stats_hidden(layers, masked), recount(layers, masked));
    };

    let (full, next) = route(
        &layers,
        Plan::Roots,
        &[
            put(0, 1, "red"),
            put(1, 2, "red red ash ash"),
            put(2, 3, ""),
        ],
        0,
    );
    assert!(full);
    layers = next;
    check(&layers, &[]);
    assert_eq!(
        stats(&layers),
        (3, 5),
        "an empty live document keeps its row"
    );
    assert_eq!(layers.base.rows(), 3);
    assert_eq!(layers.base.posting_count(), 3);

    let (full, next) = route(&layers, Plan::Delta, &[put(1, 4, "ash ash ash")], 1);
    assert!(!full);
    layers = next;
    check(&layers, &[]);
    assert_eq!(stats(&layers), (3, 4));
    assert_eq!(layers.delta.rows(), 1);

    let (full, next) = route(&layers, Plan::Delta, &[delete(0, 5)], 2);
    assert!(!full, "one row remains shared with the base");
    layers = next;
    check(&layers, &[]);
    assert_eq!(stats(&layers), (2, 3), "tombstones leave the live corpus");
    assert_eq!(layers.delta.rows(), 2, "overrides coalesce across updates");
    assert_eq!(layers.get(0).expect("tombstone").length, None);
    check(&layers, &[0]);
    assert_eq!(
        stats_hidden(&layers, &[0]),
        (2, 3),
        "tombstone is not subtracted twice"
    );

    let (full, next) = route(&layers, Plan::Delta, &[put(2, 6, "red")], 3);
    assert!(full, "the override now shadows every base row");
    layers = next;
    check(&layers, &[]);
    assert_eq!(stats(&layers), (2, 4));
    assert_eq!(layers.delta, Block::default());

    let (full, next) = route(&layers, Plan::Roots, &[delete(1, 7)], 0);
    assert!(full);
    layers = next;
    check(&layers, &[]);
    assert_eq!(stats(&layers), (1, 1));

    let (full, next) = route(&layers, Plan::Delta, &[restore(0, 8, "red ash")], 2);
    assert!(!full);
    layers = next;
    check(&layers, &[]);
    check(&layers, &[0]);
    check(&layers, &[1]);
    check(&layers, &[0, 1]);
    assert_eq!(stats(&layers), (2, 3));
    assert_eq!(
        hits(&layers, &["red"], &[]),
        vec![(0, Some(2), 1), (2, Some(1), 1)]
    );
    assert_eq!(layers.get(0).expect("restored").previous, Some(vid(7)));
    assert_eq!(stats_hidden(&layers, &[2]), (1, 2));
    assert_eq!(hits(&layers, &["red"], &[2]), vec![(0, Some(2), 1)]);
    assert_eq!(stats_hidden(&layers, &[1]), (2, 3));
    check(&layers, &[2]);
}

#[test]
fn masks_and_terms_limit_candidate_visits() {
    let (_, layers) = route(
        &Layers::default(),
        Plan::Delta,
        &[
            put(0, 1, "red"),
            put(1, 2, "red red ash ash"),
            put(2, 3, "ash"),
        ],
        0,
    );
    assert_eq!(stats(&layers), (3, 6));
    assert_eq!(
        hits(&layers, &["red"], &[]),
        vec![(0, Some(1), 1), (1, Some(4), 2)]
    );
    assert_eq!(stats_hidden(&layers, &[1]), (2, 2));
    assert_eq!(hits(&layers, &["red"], &[1]), vec![(0, Some(1), 1)]);
    assert_eq!(hits(&layers, &["red", "ash"], &[1]), vec![]);
    assert_eq!(stats_hidden(&layers, &[2]), (2, 5));

    // A tombstone and a rewrite to nonmatching text both mask the base.
    let (full, next) = route(&layers, Plan::Delta, &[delete(0, 4), put(2, 5, "blue")], 2);
    assert!(!full);
    assert_eq!(next.delta.rows(), 2);
    assert_eq!(hits(&next, &["red"], &[]), vec![(1, Some(4), 2)]);
    assert_eq!(hits(&next, &["ash"], &[]), vec![(1, Some(4), 2)]);
    assert_eq!(hits(&next, &["blue"], &[]), vec![(2, Some(1), 1)]);
    assert_eq!(
        stats(&next),
        (2, 5),
        "deleted and rewritten keys leave the corpus"
    );
    assert_eq!(
        stats_hidden(&next, &[0]),
        (2, 5),
        "tombstones subtract once"
    );

    let (full, next) = route(&next, Plan::Delta, &[put(2, 6, "blue blue")], 2);
    assert!(!full);
    assert_eq!(next.delta.rows(), 2, "coalesced override keeps both keys");
    assert_eq!(
        next.delta.posting_count(),
        1,
        "no duplicate postings per key"
    );
    assert_eq!(next.delta.terms["blue"], vec![(2, 2)]);
    assert_eq!(hits(&next, &["blue"], &[]), vec![(2, Some(2), 2)]);
    assert_eq!(stats(&next), (2, 6));
}

#[test]
fn refused_and_erased_edits_own_no_body() {
    let (full, next) = route(
        &Layers::default(),
        Plan::Delta,
        &[indexed(0, 1, Edit::Denied)],
        0,
    );
    assert!(full);
    assert_eq!(
        next.base,
        Block::default(),
        "a refused write changes nothing"
    );

    let layers = seed();
    let (full, next) = route(&layers, Plan::Delta, &[indexed(0, 3, Edit::Denied)], 0);
    assert!(!full);
    assert_eq!(next.delta, Block::default());

    let (full, next) = route(
        &Layers::default(),
        Plan::Delta,
        &[indexed(0, 1, Edit::Erased)],
        0,
    );
    assert!(full);
    assert_eq!(next.base.rows(), 1);
    assert_eq!(next.base.posting_count(), 0);
    assert_eq!(next.get(0).expect("erased key").length, None);
    assert_eq!(stats(&next), (0, 0));
    assert_eq!(hits(&next, &["red"], &[]), vec![]);
}

#[test]
fn blocks_round_trip_through_serde() {
    let (_, layers) = route(&Layers::default(), Plan::Delta, &[put(0, 1, "red ash")], 0);
    let (_, layers) = route(&layers, Plan::Delta, &[put(5, 2, "ash ash")], 2);
    let encoded = serde_json::to_string(&layers).expect("encode layers");
    let decoded: Layers = serde_json::from_str(&encoded).expect("decode layers");
    assert_eq!(decoded, layers);
    let encoded = serde_json::to_string(&layers.delta).expect("encode block");
    let decoded: Block = serde_json::from_str(&encoded).expect("decode block");
    assert_eq!(decoded, layers.delta);
    assert_eq!(decoded.rows(), 1);
    assert_eq!(decoded.posting_count(), 1);
}
