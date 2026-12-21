//! D077 verification-only custody of a closed continuing local history.
//! Exercises full closed-store directory handoff cuts, not per-window abstract
//! slots, and makes no latency or power-cut durability claim.

use std::fs;

use qoredb::handoff::branches::{Delivery, Point, View};
use qoredb::quorum::{Config, Decision, Head, Transaction};

use super::harness::{self, copy_tree};
use super::{Copies, Snapshot};

#[path = "custody/handoff.rs"]
mod handoff;

#[path = "custody/cases.rs"]
mod cases;

const WRITE_MASK: u8 = 1;
const CONTINUE_ID: u64 = 901;
const CONTINUE_TIME: i64 = 23;
const CONTINUE_BYTES: usize = 64;
const REOPEN_TERM: u64 = 3;

#[derive(Debug, Clone)]
pub(super) struct Expected {
    prefix: Snapshot,
    config: Config,
    head: Head,
    view: View,
    point: Point,
    feed: Vec<Delivery>,
    inventory: handoff::Inventory,
    selector: handoff::Selector,
    intent: Transaction,
    decisions: Vec<Decision>,
}

#[derive(Debug)]
pub struct Summary {
    pub histories: usize,
    pub cuts: usize,
    pub destination_states: usize,
    pub source_states: usize,
    pub inventory_files: usize,
    pub inventory_bytes: u64,
    pub copies: usize,
    pub reflink_files: usize,
    pub fallback_files: usize,
    pub source_usable: usize,
    pub destination_usable: usize,
    pub loss_refusals: usize,
    pub retire_allowed: usize,
    pub retire_denied: usize,
    pub semantic_checks: usize,
    pub retries_verified: usize,
    pub copy_complete_cuts: usize,
    pub publication_verified_cuts: usize,
    pub copy_only_counterexamples: usize,
}

pub fn custody_suite() -> Result<Summary, String> {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let root_path = root.path();
    let mut copies = Copies::default();

    let template = root_path.join("prefix");
    let prefix = harness::build_prefix(&template)?;
    let prefix_inventory = handoff::Inventory::capture(&template)?;
    let prefix_selector =
        handoff::Selector::derive(&prefix.config, &prefix.head, &prefix_inventory);

    let history_root = root_path.join("history");
    let expected = cases::build_history(&template, &prefix, &history_root, &mut copies)?;

    let unrelated_root = root_path.join("unrelated");
    let unrelated_selector = cases::build_unrelated(&unrelated_root)?;

    let fixtures = cases::Fixtures {
        history: &history_root,
        expected: &expected,
        prefix_root: &template,
        prefix_selector: &prefix_selector,
        unrelated_root: &unrelated_root,
        unrelated_selector: &unrelated_selector,
    };

    let mut cut = 0usize;
    let mut scratch = 0usize;
    let mut summary = Summary {
        histories: 1,
        cuts: 0,
        destination_states: cases::DAMAGES.len(),
        source_states: 2,
        inventory_files: expected.inventory.entries.len(),
        inventory_bytes: expected.inventory.bytes,
        copies: 0,
        reflink_files: 0,
        fallback_files: 0,
        source_usable: 0,
        destination_usable: 0,
        loss_refusals: 0,
        retire_allowed: 0,
        retire_denied: 0,
        semantic_checks: 0,
        retries_verified: 0,
        copy_complete_cuts: 0,
        publication_verified_cuts: 0,
        copy_only_counterexamples: 0,
    };

    for damage in cases::DAMAGES {
        for has_source in [true, false] {
            let cut_dir = root_path.join(format!(
                "cut-{cut:02}-{}-{source}",
                damage.name(),
                source = if has_source { "present" } else { "lost" }
            ));
            fs::create_dir(&cut_dir).map_err(|e| e.to_string())?;
            let source_path = cut_dir.join("source");
            copy_tree(&history_root, &source_path, &mut copies)?;
            if !has_source {
                fs::remove_dir_all(&source_path).map_err(|e| e.to_string())?;
            }
            let destination = cut_dir.join("destination");
            let selector_path = cut_dir.join("selected.json");
            cases::stage_destination(damage, &destination, &selector_path, &fixtures, &mut copies)?;

            let report =
                handoff::inspect_handoff(&source_path, &destination, &selector_path, &expected)?;
            if report.copy_complete != damage.copy_complete_expected()
                || report.publication_verified != damage.publication_verified_expected()
                || !damage.selector_matches(&report.selector)
            {
                return Err(format!(
                    "{} source_present={has_source}: unexpected independent report {report:?}",
                    damage.name()
                ));
            }
            if report.source_usable() != has_source {
                return Err(format!(
                    "{} source_present={has_source}: source usability changed: {report:?}",
                    damage.name()
                ));
            }

            if has_source {
                if report.source_usable() {
                    let target = root_path.join(format!("reopen-{scratch:02}"));
                    scratch += 1;
                    cases::recheck_history(
                        &source_path,
                        &expected,
                        &mut copies,
                        &target,
                        &format!("{} source", damage.name()),
                    )?;
                    summary.semantic_checks += 1;
                    summary.retries_verified += 1;
                }
                if damage.publication_verified_expected() {
                    handoff::retire_last_source(&report)?;
                    summary.retire_allowed += 1;
                } else {
                    if handoff::retire_last_source(&report).is_ok() {
                        return Err(format!(
                            "{}: retired last source without verified destination",
                            damage.name()
                        ));
                    }
                    summary.retire_denied += 1;
                }
            } else if damage.publication_verified_expected() {
                handoff::refuse_loss_of_both(&report)?;
            } else {
                if handoff::refuse_loss_of_both(&report).is_ok() {
                    return Err(format!(
                        "{}: loss of both physical copies was not refused",
                        damage.name()
                    ));
                }
                summary.loss_refusals += 1;
            }

            if report.source_usable() {
                summary.source_usable += 1;
            }
            if report.destination_usable() {
                summary.destination_usable += 1;
                let target = root_path.join(format!("reopen-{scratch:02}"));
                scratch += 1;
                cases::recheck_history(
                    &destination,
                    &expected,
                    &mut copies,
                    &target,
                    &format!("{} destination", damage.name()),
                )?;
                summary.semantic_checks += 1;
                summary.retries_verified += 1;
            }
            if report.copy_complete {
                summary.copy_complete_cuts += 1;
                if !report.publication_verified {
                    summary.copy_only_counterexamples += 1;
                }
            }
            if report.publication_verified {
                summary.publication_verified_cuts += 1;
            }
            println!(
                "custody cut={} damage={} source_present={} source={:?} copy_complete={} \
                 publication={} destination={:?}",
                cut,
                damage.name(),
                has_source,
                report.source,
                report.copy_complete,
                report.publication_verified,
                report.destination
            );
            summary.cuts += 1;
            cut += 1;
        }
    }

    if handoff::Inventory::capture(&history_root)? != expected.inventory {
        return Err("retained closed history changed".into());
    }
    if handoff::Inventory::capture(&template)? != prefix_inventory {
        return Err("retained closed prefix changed".into());
    }
    if handoff::Inventory::capture(&unrelated_root)?.pin != unrelated_selector.inventory {
        return Err("retained unrelated fixture changed".into());
    }

    summary.copies = copies.files;
    summary.reflink_files = copies.reflink;
    summary.fallback_files = copies.fallback;
    println!(
        "custody counterexample: copy_complete=true publication_verified=false \
         retire=refused destination_usable=false ({})",
        summary.copy_only_counterexamples
    );
    println!(
        "custody control: copy_complete=true publication_verified=true \
         retire=allowed destination_usable=true ({})",
        summary.publication_verified_cuts
    );
    println!(
        "custody scope: full closed-store migration, not per-window abstract slots; \
         no latency or durability claim"
    );
    Ok(summary)
}

#[test]
fn physical_handoff_custody_requires_verified_publication() {
    let summary = custody_suite().unwrap_or_else(|error| panic!("custody suite failed: {error}"));
    assert_eq!(summary.histories, 1);
    assert_eq!(summary.destination_states, cases::DAMAGES.len());
    assert_eq!(summary.destination_states, 9);
    assert_eq!(summary.source_states, 2);
    assert_eq!(summary.cuts, 18);
    assert_eq!(summary.inventory_files, 16);
    assert!(summary.inventory_bytes > 0);
    assert_eq!(summary.source_usable, 9);
    assert_eq!(summary.destination_usable, 2);
    assert_eq!(summary.loss_refusals, 8);
    assert_eq!(summary.retire_allowed, 1);
    assert_eq!(summary.retire_denied, 8);
    assert_eq!(summary.semantic_checks, 11);
    assert_eq!(summary.retries_verified, 11);
    assert_eq!(summary.copy_complete_cuts, 8);
    assert_eq!(summary.publication_verified_cuts, 2);
    assert_eq!(summary.copy_only_counterexamples, 6);
    assert_eq!(
        summary.copies,
        summary.reflink_files + summary.fallback_files
    );
    assert!(summary.copies > 0);
    println!("custody suite {summary:?}");
}
