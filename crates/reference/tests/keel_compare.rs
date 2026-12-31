//! Independent comparison of Keel guarded transactions with the ordinary store.
#![forbid(unsafe_code)]

#[path = "keel_compare/checks.rs"]
mod checks;
#[path = "keel_compare/harness.rs"]
mod harness;
#[path = "keel_compare/workload.rs"]
mod workload;

#[test]
fn guarded_transactions_match_ordinary_store_across_reopen() {
    checks::run();
}
