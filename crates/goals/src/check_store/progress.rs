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
];

fn checks() -> impl Iterator<Item = &'static str> {
    INVENTORIES.iter().flat_map(|(_, ids)| ids.iter().copied())
}

pub(super) fn inventory(schema: &str) -> Result<Vec<&'static str>, GoalError> {
    let mut checks = Vec::new();
    for &(version, additions) in INVENTORIES {
        checks.extend_from_slice(additions);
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
mod tests {
    use super::*;
    use serde_json::json;

    fn report() -> super::super::report::Report {
        let artifact = Artifact {
            path: "test".into(),
            sha256: "1".repeat(64),
            bytes: 1,
        };
        let mut run = Session::new(artifact.clone(), artifact, "generated".into(), false);
        run.record("init", "store", true, "".into());
        run.fail("ingest.prefix", "store", "error".into());
        close(&mut run);
        run.finish()
    }

    #[test]
    fn never_turn_unchecked_into_fixed_or_passed() {
        let mut report = report();
        assert_eq!(report.counts.unchecked, checks().count() as u64 - 2);
        let plan = &report.plan.sha256;
        let previous = Baseline::parse(&serde_json::to_vec(&report).unwrap(), plan).unwrap();
        report.checks[0].status = "fail";
        report.checks[1].status = "pass";
        report.checks[2].status = "pass";
        let delta = previous.compare(&report.checks);
        assert_eq!(delta.fixed, ["ingest.prefix"]);
        assert_eq!(delta.newly_verified, ["pin.cut"]);
        assert_eq!(delta.regressed, ["init"]);
    }

    fn complete(
        partition: Option<super::super::partition::Observation>,
        tier: Option<super::super::tier::Observation>,
    ) -> super::super::report::Report {
        let artifact = Artifact {
            path: "test".into(),
            sha256: "1".repeat(64),
            bytes: 1,
        };
        let mut run = Session::new(artifact.clone(), artifact, "generated".into(), false);
        for id in checks() {
            if matches!(
                id,
                "ingest.grouped"
                    | "audit.auto_recovery"
                    | "tier.frame_damage"
                    | "tier.cache_damage"
            ) {
                run.unchecked(id, "test", "not run".into());
            } else {
                run.record(id, "test", true, "".into());
            }
        }
        run.partition = partition;
        run.tier = tier;
        close(&mut run);
        run.finish()
    }

    #[test]
    fn early_partition_failure_remains_comparable_before_any_audit_evidence() {
        let mut failed = complete(None, Some(super::super::tier::fixture()));
        let mut tail = false;
        for check in &mut failed.checks {
            if check.id == "partition.answers" {
                tail = true;
                check.status = "fail";
                failed.counts.passed -= 1;
                failed.counts.failed += 1;
            } else if tail && check.status == "pass" {
                check.status = "unchecked";
                failed.counts.passed -= 1;
                failed.counts.unchecked += 1;
            }
        }
        failed.tier = None;
        Baseline::parse(&serde_json::to_vec(&failed).unwrap(), &failed.plan.sha256).unwrap();
        failed.partition = Some(super::super::partition::fixture());
        assert!(
            Baseline::parse(&serde_json::to_vec(&failed).unwrap(), &failed.plan.sha256).is_err()
        );
    }

    #[test]
    fn partition_evidence_must_match_its_check() {
        let tier = Some(super::super::tier::fixture());
        let good = complete(Some(super::super::partition::fixture()), tier);
        Baseline::parse(&serde_json::to_vec(&good).unwrap(), &good.plan.sha256).unwrap();
        let mut forged = complete(Some(super::super::partition::fixture()), tier);
        forged.partition.as_mut().unwrap().directory_bytes = 0;
        assert!(
            Baseline::parse(&serde_json::to_vec(&forged).unwrap(), &forged.plan.sha256).is_err()
        );
        let missing = complete(None, tier);
        assert!(
            Baseline::parse(&serde_json::to_vec(&missing).unwrap(), &missing.plan.sha256).is_err()
        );
    }

    #[test]
    fn tier_evidence_must_match_its_check() {
        let partition = Some(super::super::partition::fixture());
        let good = complete(partition, Some(super::super::tier::fixture()));
        Baseline::parse(&serde_json::to_vec(&good).unwrap(), &good.plan.sha256).unwrap();
        let mut forged = complete(partition, Some(super::super::tier::fixture()));
        forged.tier.as_mut().unwrap().parked_locator_bytes = 0;
        assert!(
            Baseline::parse(&serde_json::to_vec(&forged).unwrap(), &forged.plan.sha256).is_err()
        );
        let missing = complete(partition, None);
        assert!(
            Baseline::parse(&serde_json::to_vec(&missing).unwrap(), &missing.plan.sha256).is_err()
        );
    }

    fn with_proofs(cache: bool) -> super::super::report::Report {
        let mut report = complete(
            Some(super::super::partition::fixture()),
            Some(super::super::tier::fixture()),
        );
        for check in &mut report.checks {
            if check.id == "tier.frame_damage" || (cache && check.id == "tier.cache_damage") {
                check.status = "pass";
                report.counts.passed += 1;
                report.counts.unchecked -= 1;
            }
        }
        report.tier_read = Some(super::super::tier_read::fixture());
        report.tier_cache = cache.then(super::super::tier_cache::fixture);
        report
    }

    #[test]
    fn frame_read_evidence_must_match_its_own_check() {
        let mut r = with_proofs(false);
        let parse = |r: &super::super::report::Report| {
            Baseline::parse(&serde_json::to_vec(r).unwrap(), &r.plan.sha256)
        };
        parse(&r).unwrap();
        r.tier_read.as_mut().unwrap().covered_whole_reads = 1;
        assert!(parse(&r).is_err());
        r.tier_read = None;
        assert!(parse(&r).is_err());
    }

    #[test]
    fn transient_cache_evidence_must_match_its_own_check() {
        let mut r = with_proofs(true);
        let parse = |r: &super::super::report::Report| {
            Baseline::parse(&serde_json::to_vec(r).unwrap(), &r.plan.sha256)
        };
        parse(&r).unwrap();
        let o = r.tier_cache.as_mut().unwrap();
        o.cold_whole_bytes += 1;
        o.saved_bytes += 2;
        assert!(parse(&r).is_err());
        r.tier_cache = Some(super::super::tier_cache::fixture());
        r.tier_cache.as_mut().unwrap().resident_bytes = 225;
        assert!(parse(&r).is_err());
        r.tier_cache = None;
        assert!(parse(&r).is_err());
    }

    #[test]
    fn historical_inventories_keep_their_denominators() {
        let counts: Vec<_> = INVENTORIES
            .iter()
            .map(|(schema, _)| inventory(schema).unwrap().len())
            .collect();
        assert_eq!(counts, [29, 38, 49, 58, 68, 78, 83, 90, 100, 109, 117, 125]);
        assert_eq!(INVENTORIES.last().unwrap().0, REPORT_SCHEMA);
    }

    #[test]
    fn an_earlier_cache_failure_remains_recordable_without_evidence() {
        let partition = Some(super::super::partition::fixture());
        let tier = Some(super::super::tier::fixture());
        let mut failed = complete(partition, tier);
        for check in &mut failed.checks {
            if check.id == "tier.cache_miss_hit" {
                check.status = "fail";
                failed.counts.passed -= 1;
                failed.counts.failed += 1;
            }
        }
        assert!(failed.tier_cache.is_none());
        Baseline::parse(&serde_json::to_vec(&failed).unwrap(), &failed.plan.sha256).unwrap();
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
            delta.lost_coverage.is_empty()
                && delta.fixed.is_empty()
                && delta.newly_verified.is_empty()
        );
        old["schema"] = json!(REPORT_SCHEMA);
        assert!(Baseline::parse(&serde_json::to_vec(&old).unwrap(), &current.plan.sha256).is_err());
    }

    #[test]
    fn reject_changed_plan_forged_counts_or_repeated_checks() {
        let mut record = serde_json::to_value(report()).unwrap();
        let rejected = |r: &serde_json::Value, plan: &str| {
            Baseline::parse(&serde_json::to_vec(r).unwrap(), plan).is_err()
        };
        assert!(rejected(&record, "different"));
        let plan = "1".repeat(64);
        record["counts"]["passed"] = json!(20);
        assert!(rejected(&record, &plan));
        record["counts"]["passed"] = json!(1);
        record["checks"][0]["id"] = json!("ingest.prefix");
        assert!(rejected(&record, &plan));
    }
}
