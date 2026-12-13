use super::super::super::{Document, Error, Plan};
use super::super::{Block, Layers};
use super::*;

#[test]
fn unsorted_mutations_are_canonical_and_new_blocks_drop_erased_postings() {
    let (_, mut layers) = route(
        &Layers::default(),
        Plan::Roots,
        &[put(5, 1, "red private"), put(2, 2, "red"), put(1, 3, "red")],
        0,
    );
    assert_eq!(layers.base.terms["red"], [(1, 1), (2, 1), (5, 1)]);
    layers.base.redact(&hidden(&[5]));
    assert!(!layers.base.terms.contains_key("private"));
    assert_eq!(layers.base.terms["red"], [(1, 1), (2, 1)]);
    assert_eq!(stats(&layers), (2, 2));
}

#[test]
fn roots_returns_the_merged_base() {
    let layers = seed();
    let (_, delta) = route(&layers, Plan::Delta, &[put(0, 3, "ash")], 2);
    let (full, next) = route(&delta, Plan::Roots, &[put(2, 4, "red")], 0);
    assert!(full, "Roots maintains complete blocks");
    assert_eq!(next.base.rows(), 3);
    assert_eq!(next.delta, Block::default(), "the override is collapsed");
    assert_eq!(next.base.terms["red"], vec![(1, 2), (2, 1)]);
    assert_eq!(next.base.terms["ash"], vec![(0, 1), (1, 2)]);
    assert_eq!(next.base.posting_count(), 4);
    assert_eq!(stats(&next), (3, 6));
    assert_eq!(
        hits(&next, &["red"], &[]),
        vec![(1, Some(4), 2), (2, Some(1), 1)]
    );
    let entries = next.entries();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[&0].id, vid(3));
    assert_eq!(entries[&1].id, vid(2));
    assert_eq!(entries[&2].length, Some(1));
}

#[test]
fn a_fully_shadowed_base_collapses_in_every_arm() {
    let (_, layers) = route(
        &Layers::default(),
        Plan::Delta,
        &[put(0, 1, "red"), put(1, 2, "red red ash ash")],
        0,
    );
    let (full, next) = route(
        &layers,
        Plan::Delta,
        &[put(0, 3, "ash"), put(1, 4, "ash")],
        0,
    );
    assert!(full, "D == B means no shared rows remain");
    assert_eq!(next.base.rows(), 2);
    assert_eq!(next.base.posting_count(), 2);
    assert!(
        !next.base.terms.contains_key("red"),
        "superseded terms are removed"
    );
    assert_eq!(
        hits(&next, &["ash"], &[]),
        vec![(0, Some(1), 1), (1, Some(1), 1)]
    );
    assert_eq!(stats(&next), (2, 2));
}

#[test]
fn adaptive_materialises_only_above_b_minus_d_rows() {
    let docs: Vec<Document> = (0..6)
        .map(|key| put(key, u64::from(key) + 1, "red"))
        .collect();
    let (full, base) = route(&Layers::default(), Plan::Delta, &docs, 0);
    assert!(full);
    assert_eq!(base.base.rows(), 6);
    assert_eq!(base.base.posting_count(), 6);
    let update = [put(0, 10, "ash")];
    // B - D == 5 extra rows: a tie at 5 keeps Delta.
    let (full, next) = route(&base, Plan::Adaptive, &update, 4);
    assert!(!full);
    assert_eq!(next.delta.rows(), 1);
    assert_eq!(next.base.rows(), 6, "adaptive Delta keeps the base link");
    let (full, _) = route(&base, Plan::Adaptive, &update, 5);
    assert!(!full, "ties choose Delta");
    let (full, next) = route(&base, Plan::Adaptive, &update, 6);
    assert!(full, "heat above B - D pays for a full block");
    assert_eq!(next.base.rows(), 6);
    assert_eq!(next.base.terms["red"].len(), 5);
    assert_eq!(hits(&next, &["red"], &[]).len(), 5);
    let (full, next) = route(&base, Plan::Delta, &update, 100);
    assert!(!full, "Delta stays delta regardless of heat");
    assert_eq!(next.delta.rows(), 1);
}
#[test]
fn override_to_nonmatching_text_hides_the_base_posting() {
    let (_, layers) = route(
        &Layers::default(),
        Plan::Delta,
        &[put(0, 1, "red"), put(1, 2, "ash")],
        0,
    );
    let (full, next) = route(&layers, Plan::Delta, &[put(0, 3, "blue")], 2);
    assert!(!full, "one row is still shared with the base");
    assert_eq!(hits(&next, &["red"], &[]), vec![]);
    assert_eq!(hits(&next, &["blue"], &[]), vec![(0, Some(1), 1)]);
    assert_eq!(stats(&next), (2, 2));
    let (full, next) = route(&next, Plan::Delta, &[put(0, 4, "red red")], 2);
    assert!(!full);
    assert_eq!(next.delta.rows(), 1);
    assert_eq!(next.delta.posting_count(), 1);
    assert_eq!(hits(&next, &["blue"], &[]), vec![]);
    assert_eq!(hits(&next, &["red"], &[]), vec![(0, Some(2), 2)]);
    assert_eq!(stats(&next), (2, 3));
}
#[test]
fn invalid_keys_and_tiles_are_refused() {
    let reserved = indexed(255, 1, Edit::Put("red".into()));
    let result = Layers::default().update(Plan::Delta, &[reserved], 0);
    assert!(matches!(result, Err(Error::Invalid)));

    let mixed = [
        indexed(0, 1, Edit::Put("red".into())),
        indexed(9, 2, Edit::Put("red".into())),
    ];
    let result = Layers::default().update(Plan::Delta, &mixed, 0);
    assert!(
        matches!(result, Err(Error::Invalid)),
        "one block is one tile"
    );

    // A block already confined to a tile rejects an update for another tile.
    let (_, layers) = route(&Layers::default(), Plan::Delta, &[put(0, 1, "red")], 0);
    let result = layers.update(Plan::Delta, &[put(8, 2, "red")], 0);
    assert!(matches!(result, Err(Error::Invalid)));
}
