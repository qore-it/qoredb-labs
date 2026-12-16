//! Historical check inventories and the appended-version comparison.
use super::*;

#[test]
fn historical_inventories_keep_their_denominators() {
    let mut counts: Vec<_> = INVENTORIES
        .iter()
        .map(|(schema, _)| inventory(schema).unwrap().len())
        .collect();
    counts.push(inventory(COMPACT_SCHEMA).unwrap().len());
    counts.push(inventory(CODE_SCHEMA).unwrap().len());
    counts.push(inventory(PACKING_SCHEMA).unwrap().len());
    counts.push(inventory(PACKING_PLAN_SCHEMA).unwrap().len());
    counts.push(inventory(PROOFS_SCHEMA).unwrap().len());
    counts.push(inventory(PLACEMENT_SCHEMA).unwrap().len());
    counts.push(inventory(WINDOW_SCHEMA).unwrap().len());
    counts.push(inventory(SCRUB_SCHEMA).unwrap().len());
    counts.push(inventory(EXTENT_SCHEMA).unwrap().len());
    counts.push(inventory(REFLINK_SCHEMA).unwrap().len());
    counts.push(inventory(REPORT_SCHEMA).unwrap().len());
    assert_eq!(
        counts,
        [
            29, 38, 49, 58, 68, 78, 83, 90, 100, 109, 117, 125, 136, 142, 151, 160, 169, 177, 188,
            198, 209, 217, 226, 231, 231
        ]
    );
    assert_eq!(
        inventory(REPORT_SCHEMA).unwrap().len(),
        *counts.last().unwrap()
    );
}
#[test]
fn new_checks_are_not_previous_failures_or_lost_coverage() {
    let current = report();
    let mut old = serde_json::to_value(&current).unwrap();
    old["schema"] = json!(LEGACY_SCHEMA);
    old["checks"]
        .as_array_mut()
        .unwrap()
        .truncate(ORIGINAL.len());
    old["counts"]["total"] = json!(ORIGINAL.len());
    old["counts"]["unchecked"] = json!(ORIGINAL.len() - 2);
    let previous =
        Baseline::parse(&serde_json::to_vec(&old).unwrap(), &current.plan.sha256).unwrap();
    let delta = previous.compare(&current.checks);
    assert_eq!(
        delta.added,
        checks().skip(ORIGINAL.len()).collect::<Vec<_>>()
    );
    assert!(
        delta.lost_coverage.is_empty() && delta.fixed.is_empty() && delta.newly_verified.is_empty()
    );
    old["schema"] = json!(REPORT_SCHEMA);
    assert!(Baseline::parse(&serde_json::to_vec(&old).unwrap(), &current.plan.sha256).is_err());
}
