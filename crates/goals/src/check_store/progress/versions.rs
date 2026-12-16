//! The appended check-store inventory: every report version and the checks it
//! added, so one denominator applies even when a binary stops at the first
//! command.
use super::super::runner::{branches, ranges, service, streams, transactions};
use qoredb_goals::GoalError;

pub(in crate::check_store) const LEGACY_SCHEMA: &str = "qoredb-goals/check-store-report/v1";
pub(in crate::check_store) const TRANSACTION_SCHEMA: &str = "qoredb-goals/check-store-report/v2";
pub(in crate::check_store) const STREAM_SCHEMA: &str = "qoredb-goals/check-store-report/v3";
pub(in crate::check_store) const BRANCH_SCHEMA: &str = "qoredb-goals/check-store-report/v4";
pub(in crate::check_store) const RANGE_SCHEMA: &str = "qoredb-goals/check-store-report/v5";
pub(in crate::check_store) const SERVICE_SCHEMA: &str = "qoredb-goals/check-store-report/v6";
pub(in crate::check_store) const GROUP_SCHEMA: &str = "qoredb-goals/check-store-report/v7";
pub(in crate::check_store) const MAINTENANCE_SCHEMA: &str = "qoredb-goals/check-store-report/v8";
pub(in crate::check_store) const PARTITION_SCHEMA: &str = "qoredb-goals/check-store-report/v9";
pub(in crate::check_store) const TIER_SCHEMA: &str = "qoredb-goals/check-store-report/v10";
pub(in crate::check_store) const TIER_READ_SCHEMA: &str = "qoredb-goals/check-store-report/v11";
pub(in crate::check_store) const TIER_CACHE_SCHEMA: &str = "qoredb-goals/check-store-report/v12";
pub(in crate::check_store) const TIER_MIRROR_SCHEMA: &str = "qoredb-goals/check-store-report/v13";
pub(in crate::check_store) const TIER_POOL_SCHEMA: &str = "qoredb-goals/check-store-report/v14";
pub(in crate::check_store) const COMPACT_SCHEMA: &str = "qoredb-goals/check-store-report/v15";
pub(in crate::check_store) const CODE_SCHEMA: &str = "qoredb-goals/check-store-report/v16";
pub(in crate::check_store) const PACKING_SCHEMA: &str = "qoredb-goals/check-store-report/v17";
pub(in crate::check_store) const PACKING_PLAN_SCHEMA: &str = "qoredb-goals/check-store-report/v18";
pub(in crate::check_store) const PROOFS_SCHEMA: &str = "qoredb-goals/check-store-report/v19";
pub(in crate::check_store) const PLACEMENT_SCHEMA: &str = "qoredb-goals/check-store-report/v20";
pub(in crate::check_store) const WINDOW_SCHEMA: &str = "qoredb-goals/check-store-report/v21";
pub(in crate::check_store) const SCRUB_SCHEMA: &str = "qoredb-goals/check-store-report/v22";
pub(in crate::check_store) const EXTENT_SCHEMA: &str = "qoredb-goals/check-store-report/v23";
pub(in crate::check_store) const REFLINK_SCHEMA: &str = "qoredb-goals/check-store-report/v24";

fn v15() -> [&'static [&'static str]; 2] {
    [service::DONOR_CHECKS, service::COMPACT_CHECKS]
}

fn v16() -> [&'static [&'static str]; 1] {
    [service::CODE_CHECKS]
}

fn v17() -> [&'static [&'static str]; 1] {
    [service::PACKING_CHECKS]
}

fn v18() -> [&'static [&'static str]; 1] {
    [service::PACKING_PLAN_CHECKS]
}

fn v19() -> [&'static [&'static str]; 1] {
    [service::PROOF_CHECKS]
}

fn v20() -> [&'static [&'static str]; 1] {
    [service::PLACEMENT_CHECKS]
}

fn v21() -> [&'static [&'static str]; 1] {
    [service::WINDOW_CHECKS]
}

fn v22() -> [&'static [&'static str]; 1] {
    [service::SCRUB_CHECKS]
}

fn v23() -> [&'static [&'static str]; 1] {
    [service::EXTENT_CHECKS]
}

fn v24() -> [&'static [&'static str]; 1] {
    [service::REFLINK_CHECKS]
}
pub(in crate::check_store) const ORIGINAL: &[&str] = &[
    "init",
    "ingest.prefix",
    "pin.cut",
    "point.reads",
    "history.reads",
    "feed.prefix",
    "search.before",
    "index.partial",
    "search.partial",
    "index.complete",
    "search.ready",
    "search.index_vs_scan",
    "search.cut_file",
    "search.sparse",
    "ingest.tail",
    "search.pagination",
    "index.auto_complete",
    "search.after_writes",
    "search.late_index_vs_scan",
    "feed.full",
    "ingest.retry",
    "feed.retry",
    "feed.no_duplication",
    "audit.store",
    "backup",
    "verify",
    "restore",
    "audit.restored",
    "search.restored",
];

pub(in crate::check_store) const INVENTORIES: &[(&str, &[&str])] = &[
    (LEGACY_SCHEMA, ORIGINAL),
    (TRANSACTION_SCHEMA, transactions::CHECKS),
    (STREAM_SCHEMA, streams::CHECKS),
    (BRANCH_SCHEMA, branches::CHECKS),
    (RANGE_SCHEMA, ranges::CHECKS),
    (SERVICE_SCHEMA, service::CHECKS),
    (GROUP_SCHEMA, service::GROUP_CHECKS),
    (MAINTENANCE_SCHEMA, service::MAINTENANCE_CHECKS),
    (PARTITION_SCHEMA, service::PARTITION_CHECKS),
    (TIER_SCHEMA, service::TIER_CHECKS),
    (TIER_READ_SCHEMA, service::TIER_READ_CHECKS),
    (TIER_CACHE_SCHEMA, service::TIER_CACHE_CHECKS),
    (TIER_MIRROR_SCHEMA, service::MIRROR_CHECKS),
    (TIER_POOL_SCHEMA, service::POOL_CHECKS),
];

pub(in crate::check_store) fn checks() -> impl Iterator<Item = &'static str> {
    INVENTORIES
        .iter()
        .flat_map(|(_, ids)| ids.iter().copied())
        .chain(
            v15()
                .into_iter()
                .chain(v16())
                .chain(v17())
                .chain(v18())
                .chain(v19())
                .chain(v20())
                .chain(v21())
                .chain(v22())
                .chain(v23())
                .chain(v24())
                .flat_map(|additions| additions.iter().copied()),
        )
}

pub(in crate::check_store) fn inventory(schema: &str) -> Result<Vec<&'static str>, GoalError> {
    let mut checks = Vec::new();
    for &(version, additions) in INVENTORIES {
        checks.extend_from_slice(additions);
        if version == schema {
            return Ok(checks);
        }
    }
    for (version, additions) in [
        (COMPACT_SCHEMA, &v15()[..]),
        (CODE_SCHEMA, &v16()[..]),
        (PACKING_SCHEMA, &v17()[..]),
        (PACKING_PLAN_SCHEMA, &v18()[..]),
        (PROOFS_SCHEMA, &v19()[..]),
        (PLACEMENT_SCHEMA, &v20()[..]),
        (WINDOW_SCHEMA, &v21()[..]),
        (SCRUB_SCHEMA, &v22()[..]),
        (EXTENT_SCHEMA, &v23()[..]),
        (REFLINK_SCHEMA, &v24()[..]),
    ] {
        for addition in additions {
            checks.extend_from_slice(addition);
        }
        if version == schema {
            return Ok(checks);
        }
    }
    Err(GoalError::Invalid(
        "unknown check-store report version".into(),
    ))
}
