//! Independent comparison of Keel guarded transactions with the ordinary store.
#![forbid(unsafe_code)]

#[path = "keel_compare/checks.rs"]
mod checks;
#[path = "keel_compare/harness.rs"]
mod harness;
#[path = "keel_compare/workload.rs"]
mod workload;

use qoredb_reference::next::IndexLayout;

#[test]
fn guarded_transactions_match_ordinary_store_across_reopen() {
    checks::run(None);
}

#[test]
fn compact_index_matches_ordinary_store_across_reopen() {
    checks::run(Some(IndexLayout::Compact));
}

#[test]
fn paired_index_matches_ordinary_store_across_reopen() {
    checks::run(Some(IndexLayout::Paired));
}

#[test]
fn darn_index_matches_ordinary_store_across_reopen() {
    checks::run(Some(IndexLayout::Darn));
}
