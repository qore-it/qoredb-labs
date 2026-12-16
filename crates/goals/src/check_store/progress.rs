//! The same denominator applies even when a binary stops at the first command.
#[cfg(test)]
use super::report::REPORT_SCHEMA;
use super::report::{Artifact, CheckRow, Counts, Session};
use super::runner::{branches, ranges, service, streams, transactions};
use qoredb_goals::{GoalError, canonical::sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const LEGACY_SCHEMA: &str = "qoredb-goals/check-store-report/v1";
const TRANSACTION_SCHEMA: &str = "qoredb-goals/check-store-report/v2";
const STREAM_SCHEMA: &str = "qoredb-goals/check-store-report/v3";
const BRANCH_SCHEMA: &str = "qoredb-goals/check-store-report/v4";
const RANGE_SCHEMA: &str = "qoredb-goals/check-store-report/v5";
const SERVICE_SCHEMA: &str = "qoredb-goals/check-store-report/v6";
const GROUP_SCHEMA: &str = "qoredb-goals/check-store-report/v7";
const MAINTENANCE_SCHEMA: &str = "qoredb-goals/check-store-report/v8";
const PARTITION_SCHEMA: &str = "qoredb-goals/check-store-report/v9";
const TIER_SCHEMA: &str = "qoredb-goals/check-store-report/v10";
const TIER_READ_SCHEMA: &str = "qoredb-goals/check-store-report/v11";
const TIER_CACHE_SCHEMA: &str = "qoredb-goals/check-store-report/v12";
const TIER_MIRROR_SCHEMA: &str = "qoredb-goals/check-store-report/v13";
const TIER_POOL_SCHEMA: &str = "qoredb-goals/check-store-report/v14";
const COMPACT_SCHEMA: &str = "qoredb-goals/check-store-report/v15";
const CODE_SCHEMA: &str = "qoredb-goals/check-store-report/v16";
const PACKING_SCHEMA: &str = "qoredb-goals/check-store-report/v17";
const PACKING_PLAN_SCHEMA: &str = "qoredb-goals/check-store-report/v18";
const PROOFS_SCHEMA: &str = "qoredb-goals/check-store-report/v19";
const PLACEMENT_SCHEMA: &str = "qoredb-goals/check-store-report/v20";
const WINDOW_SCHEMA: &str = "qoredb-goals/check-store-report/v21";
const SCRUB_SCHEMA: &str = "qoredb-goals/check-store-report/v22";
const EXTENT_SCHEMA: &str = "qoredb-goals/check-store-report/v23";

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
const ORIGINAL: &[&str] = &[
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

const INVENTORIES: &[(&str, &[&str])] = &[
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

fn checks() -> impl Iterator<Item = &'static str> {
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
                .flat_map(|additions| additions.iter().copied()),
        )
}

pub(super) fn inventory(schema: &str) -> Result<Vec<&'static str>, GoalError> {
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

pub(super) fn close(session: &mut Session) {
    for id in checks() {
        if !session.checks.iter().any(|row| row.id == id) {
            session.checks.push(CheckRow {
                id: id.into(),
                group: "runner",
                status: "unchecked",
                detail: "not executed".into(),
            });
        }
    }
    if session.checks.len() != checks().count() {
        session.note("duplicate or unknown check".into());
    }
}

/// The two observations must describe one store and the same sealed objects.
fn shared_subject(
    placed: &super::placement::Observation,
    window: &super::window::Observation,
) -> bool {
    placed.control.store_id == window.online.store_id && placed.objects == window.objects
}

pub(super) fn validate_placements(
    passed: impl Fn(&str) -> bool,
    placement: Option<super::placement::Observation>,
    window: Option<super::window::Observation>,
) -> Result<(), GoalError> {
    if let Some(w) = &window
        && !placement.as_ref().is_some_and(|p| shared_subject(p, w))
    {
        return Err(GoalError::Invalid(
            "window requires the same placement subject and objects".into(),
        ));
    }
    super::placement::validate_recorded(&passed, placement)?;
    super::window::validate_recorded(passed, window)
}

/// The scrub observation must describe the same routed store and objects.
pub(super) fn validate_scrubs(
    passed: impl Fn(&str) -> bool,
    placement: Option<super::placement::Observation>,
    scrub: Option<super::scrub::Observation>,
) -> Result<(), GoalError> {
    if let Some(s) = &scrub
        && (!passed("window.audit")
            || !placement.as_ref().is_some_and(|p| {
                p.control.store_id == s.healthy.store_id && p.objects == s.objects
            }))
    {
        return Err(GoalError::Invalid(
            "scrub requires the same placement subject and objects".into(),
        ));
    }
    super::scrub::validate_recorded(passed, scrub)
}

/// The grouped extent observation must describe the same routed store and the
/// whole sixteen-range fixture the scrub and placement checks share.
pub(super) fn validate_extents(
    passed: impl Fn(&str) -> bool,
    placement: Option<super::placement::Observation>,
    scrub: Option<super::scrub::Observation>,
    extent: Option<super::extent::Observation>,
) -> Result<(), GoalError> {
    if let Some(e) = &extent
        && (!passed("scrub.audit")
            || !placement
                .as_ref()
                .is_some_and(|p| p.control.store_id == e.layout.store_id && p.objects == e.objects)
            || !scrub.as_ref().is_some_and(|s| s.objects == e.objects))
    {
        return Err(GoalError::Invalid(
            "extents require the same placement and scrub subject and objects".into(),
        ));
    }
    super::extent::validate_recorded(passed, extent)
}

#[derive(Deserialize)]
struct Recorded {
    schema: String,
    binary: Artifact,
    plan: Artifact,
    counts: Counts,
    checks: Vec<Outcome>,
    group_publication: Option<crate::bench_server::report::Publication>,
    maintenance: Option<super::maintenance::Observation>,
    partition: Option<super::partition::Observation>,
    tier: Option<super::tier::Observation>,
    tier_read: Option<super::tier_read::Observation>,
    tier_cache: Option<super::tier_cache::Observation>,
    tier_mirror: Option<super::tier_mirror::Observation>,
    tier_pool: Option<super::tier_pool::Observation>,
    tier_donors: Option<super::donors::Observation>,
    compact: Option<super::compact::Observation>,
    tier_code: Option<super::tier_code::Observation>,
    packing: Option<super::packing::Observation>,
    packing_plan: Option<super::packing_plan::Observation>,
    proofs: Option<super::proofs::Observation>,
    placement: Option<super::placement::Observation>,
    window: Option<super::window::Observation>,
    scrub: Option<super::scrub::Observation>,
    extent: Option<super::extent::Observation>,
}

#[derive(Deserialize)]
struct Outcome {
    id: String,
    status: String,
}

pub(super) struct Baseline {
    pub(super) digest: String,
    pub(super) binary: String,
    pub(super) outcomes: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
pub(super) struct Delta {
    pub previous_report_sha256: String,
    pub previous_binary_sha256: String,
    pub previous_passed: usize,
    pub previous_total: usize,
    pub added: Vec<String>,
    pub fixed: Vec<String>,
    pub newly_verified: Vec<String>,
    pub regressed: Vec<String>,
    pub lost_coverage: Vec<String>,
}

impl Baseline {
    pub fn parse(bytes: &[u8], plan: &str) -> Result<Self, GoalError> {
        let report: Recorded = serde_json::from_slice(bytes)?;
        if report.plan.sha256 != plan {
            return Err(GoalError::Invalid(
                "comparison requires a supported report schema and identical plan bytes".into(),
            ));
        }
        if report.binary.sha256.len() != 64
            || !report.binary.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(GoalError::Invalid("missing baseline binary digest".into()));
        }
        let required = inventory(&report.schema)?;
        let mut outcomes = BTreeMap::new();
        for row in report.checks {
            if !required.contains(&row.id.as_str())
                || !matches!(row.status.as_str(), "pass" | "fail" | "unchecked")
                || outcomes.insert(row.id, row.status).is_some()
            {
                return Err(GoalError::Invalid(
                    "invalid or duplicate baseline check".into(),
                ));
            }
        }
        validate_publication(
            outcomes.get("ingest.grouped").is_some_and(|s| s == "pass"),
            report.group_publication,
        )?;
        super::maintenance::validate(
            outcomes
                .get("audit.auto_recovery")
                .is_some_and(|s| s == "pass"),
            report.maintenance,
        )?;
        super::partition::validate(
            outcomes.get("partition.audit").is_some_and(|s| s == "pass"),
            report.partition,
        )?;
        super::tier::validate(
            outcomes.get("tier.audit").is_some_and(|s| s == "pass"),
            report.tier,
        )?;
        super::tier_read::validate(
            outcomes
                .get("tier.frame_damage")
                .is_some_and(|s| s == "pass"),
            report.tier_read,
        )?;
        super::tier_cache::validate_recorded(
            |id| outcomes.get(id).is_some_and(|s| s == "pass"),
            report.tier_read,
            report.tier_cache,
        )?;
        super::tier_mirror::validate_recorded(
            |id| outcomes.get(id).is_some_and(|s| s == "pass"),
            report.tier_read,
            report.tier_mirror,
        )?;
        super::tier_pool::validate_recorded(
            |id| outcomes.get(id).is_some_and(|s| s == "pass"),
            report.tier_read,
            report.tier_pool,
        )?;
        super::donors::validate_recorded(
            |id| outcomes.get(id).is_some_and(|s| s == "pass"),
            report.tier_pool,
            report.tier_donors,
        )?;
        super::compact::validate_recorded(
            |id| outcomes.get(id).is_some_and(|s| s == "pass"),
            report.compact,
        )?;
        super::tier_code::validate_recorded(
            |id| outcomes.get(id).is_some_and(|s| s == "pass"),
            report.tier_read,
            report.tier_pool,
            report.tier_donors,
            report.tier_code,
        )?;
        super::packing::validate_recorded(
            |id| outcomes.get(id).is_some_and(|s| s == "pass"),
            report.packing,
        )?;
        super::packing_plan::validate_recorded(
            |id| outcomes.get(id).is_some_and(|s| s == "pass"),
            report.packing_plan,
        )?;
        super::proofs::validate_recorded(
            |id| outcomes.get(id).is_some_and(|s| s == "pass"),
            report.packing_plan,
            report.proofs,
        )?;
        validate_placements(
            |id| outcomes.get(id).is_some_and(|s| s == "pass"),
            report.placement.clone(),
            report.window,
        )?;
        validate_extents(
            |id| outcomes.get(id).is_some_and(|s| s == "pass"),
            report.placement.clone(),
            report.scrub.clone(),
            report.extent,
        )?;
        validate_scrubs(
            |id| outcomes.get(id).is_some_and(|s| s == "pass"),
            report.placement,
            report.scrub,
        )?;
        let number = |status: &str| outcomes.values().filter(|s| *s == status).count() as u64;
        if outcomes.len() != required.len()
            || report.counts.total != required.len() as u64
            || report.counts.passed != number("pass")
            || report.counts.failed != number("fail")
            || report.counts.unchecked != number("unchecked")
        {
            return Err(GoalError::Invalid(
                "incomplete or inconsistent baseline checklist".into(),
            ));
        }
        Ok(Self {
            digest: sha256_hex(bytes),
            binary: report.binary.sha256,
            outcomes,
        })
    }

    pub fn compare(self, checks: &[CheckRow]) -> Delta {
        let mut delta = Delta {
            previous_report_sha256: self.digest,
            previous_binary_sha256: self.binary,
            previous_passed: self.outcomes.values().filter(|s| *s == "pass").count(),
            previous_total: self.outcomes.len(),
            added: Vec::new(),
            fixed: Vec::new(),
            newly_verified: Vec::new(),
            regressed: Vec::new(),
            lost_coverage: Vec::new(),
        };
        for current in checks {
            let Some(old) = self.outcomes.get(&current.id) else {
                delta.added.push(current.id.clone());
                continue;
            };
            match (old.as_str(), current.status) {
                ("fail", "pass") => delta.fixed.push(current.id.clone()),
                ("unchecked", "pass") => delta.newly_verified.push(current.id.clone()),
                ("pass", "fail") => delta.regressed.push(current.id.clone()),
                ("pass", "unchecked") => delta.lost_coverage.push(current.id.clone()),
                _ => {}
            }
        }
        delta
    }
}

pub(super) fn validate_publication(
    passed: bool,
    stats: Option<crate::bench_server::report::Publication>,
) -> Result<(), GoalError> {
    if passed != stats.is_some() || stats.is_some_and(|p| !p.fresh(8, 8, 8)) {
        return Err(GoalError::Invalid(
            "group publication evidence disagrees with checks".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
