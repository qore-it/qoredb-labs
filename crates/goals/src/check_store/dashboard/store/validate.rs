//! Cross-entry integrity and inventory validation.

use std::collections::BTreeSet;

use qoredb_goals::GoalError;

use super::{Entry, HISTORY_SCHEMA, MAX_PAIRS, count, count_checks, is_digest, sha256_hex};
use crate::check_store::progress::inventory;

pub(super) fn validate_entries(entries: &[Entry]) -> Result<(), GoalError> {
    let mut digests = BTreeSet::new();
    let mut plan: Option<&str> = None;
    let mut previous: BTreeSet<String> = BTreeSet::new();
    let mut parent = None;
    for (index, entry) in entries.iter().enumerate() {
        if entry.sequence != index as u64 + 1 {
            return Err(GoalError::Invalid(format!(
                "history sequence gap: expected {}, found {}",
                index + 1,
                entry.sequence
            )));
        }
        if entry.schema != HISTORY_SCHEMA
            || !matches!(entry.status.as_str(), "passed" | "failed")
            || (entry.status == "passed" && entry.counts.passed != entry.counts.total)
        {
            return Err(GoalError::Invalid(
                "history entry format is unsupported".into(),
            ));
        }
        if !is_digest(&entry.report_sha256)
            || !is_digest(&entry.plan_sha256)
            || !is_digest(&entry.binary_sha256)
        {
            return Err(GoalError::Invalid(
                "history entry digest is malformed".into(),
            ));
        }
        if entry.previous != parent {
            return Err(GoalError::Invalid(
                "history entry has the wrong predecessor".into(),
            ));
        }
        parent = Some(sha256_hex(&serde_json::to_vec(entry)?));
        let expected = inventory(&entry.report_schema)?;
        if entry.checks.len() != expected.len()
            || !entry
                .checks
                .iter()
                .all(|c| expected.contains(&c.id.as_str()))
        {
            return Err(GoalError::Invalid(
                "history checklist does not match its report schema".into(),
            ));
        }
        count_checks(&entry.checks)?;
        super::super::ranges::validate(entry)?;
        super::super::validate_publication(entry)?;
        crate::check_store::maintenance::validate(
            entry
                .checks
                .iter()
                .any(|c| c.id == "audit.auto_recovery" && c.status == "pass"),
            entry.metrics.maintenance,
        )?;
        crate::check_store::partition::validate(
            entry
                .checks
                .iter()
                .any(|c| c.id == "partition.audit" && c.status == "pass"),
            entry.metrics.partition,
        )?;
        crate::check_store::tier::validate(
            entry
                .checks
                .iter()
                .any(|c| c.id == "tier.audit" && c.status == "pass"),
            entry.metrics.tier,
        )?;
        crate::check_store::tier_read::validate(
            entry
                .checks
                .iter()
                .any(|c| c.id == "tier.frame_damage" && c.status == "pass"),
            entry.metrics.tier_read,
        )?;
        crate::check_store::tier_cache::validate_recorded(
            |id| {
                entry
                    .checks
                    .iter()
                    .any(|c| c.id == id && c.status == "pass")
            },
            entry.metrics.tier_read,
            entry.metrics.tier_cache,
        )?;
        crate::check_store::tier_mirror::validate_recorded(
            |id| {
                entry
                    .checks
                    .iter()
                    .any(|c| c.id == id && c.status == "pass")
            },
            entry.metrics.tier_read,
            entry.metrics.tier_mirror,
        )?;
        crate::check_store::tier_pool::validate_recorded(
            |id| {
                entry
                    .checks
                    .iter()
                    .any(|c| c.id == id && c.status == "pass")
            },
            entry.metrics.tier_read,
            entry.metrics.tier_pool,
        )?;
        crate::check_store::donors::validate_recorded(
            |id| {
                entry
                    .checks
                    .iter()
                    .any(|c| c.id == id && c.status == "pass")
            },
            entry.metrics.tier_pool,
            entry.metrics.tier_donors,
        )?;
        crate::check_store::compact::validate_recorded(
            |id| {
                entry
                    .checks
                    .iter()
                    .any(|c| c.id == id && c.status == "pass")
            },
            entry.metrics.compact,
        )?;
        crate::check_store::tier_code::validate_recorded(
            |id| {
                entry
                    .checks
                    .iter()
                    .any(|c| c.id == id && c.status == "pass")
            },
            entry.metrics.tier_read,
            entry.metrics.tier_pool,
            entry.metrics.tier_donors,
            entry.metrics.tier_code,
        )?;
        crate::check_store::packing::validate_recorded(
            |id| {
                entry
                    .checks
                    .iter()
                    .any(|c| c.id == id && c.status == "pass")
            },
            entry.metrics.packing,
        )?;
        crate::check_store::packing_plan::validate_recorded(
            |id| {
                entry
                    .checks
                    .iter()
                    .any(|c| c.id == id && c.status == "pass")
            },
            entry.metrics.packing_plan,
        )?;
        crate::check_store::proofs::validate_recorded(
            |id| {
                entry
                    .checks
                    .iter()
                    .any(|c| c.id == id && c.status == "pass")
            },
            entry.metrics.packing_plan,
            entry.metrics.proofs,
        )?;
        crate::check_store::progress::validate_placements(
            |id| {
                entry
                    .checks
                    .iter()
                    .any(|c| c.id == id && c.status == "pass")
            },
            entry.metrics.placement.clone(),
            entry.metrics.window.clone(),
        )?;
        crate::check_store::progress::validate_scrubs(
            |id| {
                entry
                    .checks
                    .iter()
                    .any(|c| c.id == id && c.status == "pass")
            },
            entry.metrics.placement.clone(),
            entry.metrics.scrub.clone(),
        )?;
        crate::check_store::progress::validate_extents(
            |id| {
                entry
                    .checks
                    .iter()
                    .any(|c| c.id == id && c.status == "pass")
            },
            entry.metrics.placement.clone(),
            entry.metrics.scrub.clone(),
            entry.metrics.extent.clone(),
        )?;
        crate::check_store::progress::validate_reflinks(
            |id| {
                entry
                    .checks
                    .iter()
                    .any(|c| c.id == id && c.status == "pass")
            },
            entry.metrics.placement.as_ref(),
            entry.metrics.scrub.as_ref(),
            entry.metrics.extent.as_ref(),
            entry.metrics.reflink.as_deref(),
        )?;
        if entry.counts != count(&entry.checks) || entry.counts.total != entry.checks.len() as u64 {
            return Err(GoalError::Invalid(
                "history entry counts disagree with its checklist".into(),
            ));
        }
        if let Some(pair) = entry.metrics.paired
            && (pair.queries == 0 || pair.queries > MAX_PAIRS)
        {
            return Err(GoalError::Invalid(
                "history paired cost observation is malformed".into(),
            ));
        }
        let current: BTreeSet<String> = entry.checks.iter().map(|c| c.id.clone()).collect();
        if !previous.is_subset(&current) {
            return Err(GoalError::Invalid(
                "history check inventory lost checks".into(),
            ));
        }
        previous = current;
        if let Some(pin) = plan {
            if pin != entry.plan_sha256 {
                return Err(GoalError::Invalid(
                    "history entries are bound to different plans".into(),
                ));
            }
        } else {
            plan = Some(&entry.plan_sha256);
        }
        if !digests.insert(entry.report_sha256.as_str()) {
            return Err(GoalError::Invalid("history repeats a report digest".into()));
        }
    }
    Ok(())
}
