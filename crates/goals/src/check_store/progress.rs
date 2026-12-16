//! The same denominator applies even when a binary stops at the first command.

/// The appended inventory of every report version.
mod versions;

#[cfg(test)]
pub(super) use super::report::REPORT_SCHEMA;
pub(in crate::check_store) use versions::*;

use super::report::{Artifact, CheckRow, Counts, Session};
use qoredb_goals::{GoalError, canonical::sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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

/// The copy-on-write observation must describe the same routed store and the
/// whole sixteen-range fixture the extent checks ran on.
pub(super) fn validate_reflinks(
    passed: impl Fn(&str) -> bool,
    placement: Option<&super::placement::Observation>,
    scrub: Option<&super::scrub::Observation>,
    extent: Option<&super::extent::Observation>,
    reflink: Option<&super::reflink::Observation>,
) -> Result<(), GoalError> {
    if let Some(r) = reflink
        && (!passed("extent.audit")
            || !passed("reflink.admission")
            || !placement
                .as_ref()
                .is_some_and(|p| p.control.store_id == r.store_id && p.objects == r.objects)
            || !scrub.as_ref().is_some_and(|s| s.objects == r.objects)
            || !extent.as_ref().is_some_and(|e| {
                e.layout.store_id == r.store_id
                    && e.layout.width == r.width
                    && e.counts == r.counts
                    && e.objects == r.objects
            }))
    {
        return Err(GoalError::Invalid(
            "reflink repair requires the same placement, scrub and extent subject".into(),
        ));
    }
    super::reflink::validate_recorded(passed, reflink)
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
    reflink: Option<Box<super::reflink::Observation>>,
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
            report.extent.clone(),
        )?;
        validate_reflinks(
            |id| outcomes.get(id).is_some_and(|s| s == "pass"),
            report.placement.as_ref(),
            report.scrub.as_ref(),
            report.extent.as_ref(),
            report.reflink.as_deref(),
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
