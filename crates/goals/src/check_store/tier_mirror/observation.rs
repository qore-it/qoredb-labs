//! One bounded observation of second-copy protection, recorded by `tier.mirror_audit`.
use super::MIRROR_MS;
#[cfg(test)]
use super::{PAGE_MAX, PAGE_MIN};
use crate::check_store::tier::{FIRST, ROWS, SEALED, SEALED_RANGES};
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    pub rows: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub mirror_ms: u64,
    pub first_range_bytes: u64,
    pub first_two_ranges_bytes: u64,
    pub admission_disabled: u64,
    pub admission_explicit: u64,
    pub admission_default: u64,
    pub admission_modes: u64,
    pub protect_first_created: u64,
    pub protect_first_written_bytes: u64,
    pub protect_first_read_bytes: u64,
    pub protect_passes: u64,
    pub protect_created: u64,
    pub protect_written_bytes: u64,
    pub protect_primary_read_bytes: u64,
    pub protect_mirror_read_bytes: u64,
    pub protect_checked_ranges: u64,
    pub protect_inventory_matches: u64,
    pub healthy_passes: u64,
    pub healthy_checked_ranges: u64,
    pub healthy_read_bytes: u64,
    pub healthy_written_bytes: u64,
    pub partial_through: u64,
    pub partial_ranges: u64,
    pub partial_bytes: u64,
    pub partial_checked_ranges: u64,
    pub partial_passes: u64,
    pub partial_limited: u64,
    pub partial_pending: u64,
    pub partial_created: u64,
    pub partial_written_bytes: u64,
    pub partial_primary_read_bytes: u64,
    pub partial_mirror_read_bytes: u64,
    pub partial_rechecks: u64,
    pub partial_recheck_written_bytes: u64,
    pub restart_passes: u64,
    pub restart_created: u64,
    pub restart_repaired: u64,
    pub restart_written_bytes: u64,
    pub restart_read_bytes: u64,
    pub restart_inventory_matches: u64,
    pub restart_immediate: u64,
    pub paused_tier_through: u64,
    pub paused_tier_moves: u64,
    pub paused_mirror_created: u64,
    pub paused_mirror_through: u64,
    pub paused_answers: u64,
    pub recover_cases: u64,
    pub recover_created: u64,
    pub recover_repaired_primary: u64,
    pub recover_repaired_mirror: u64,
    pub recover_written_bytes: u64,
    pub recover_primary_read_bytes: u64,
    pub recover_mirror_read_bytes: u64,
    pub recover_passes: u64,
    pub repair_pages: u64,
    pub repair_checked_ranges: u64,
    pub repair_created: u64,
    pub repair_repaired_primary: u64,
    pub repair_repaired_mirror: u64,
    pub repair_written_bytes: u64,
    pub repair_primary_read_bytes: u64,
    pub repair_mirror_read_bytes: u64,
    pub repair_finished: u64,
    pub repair_usage_refusals: u64,
    pub repair_missing_written_bytes: u64,
    pub repair_missing_primary_read_bytes: u64,
    pub repair_missing_mirror_read_bytes: u64,
    pub repair_wide_checked: u64,
    pub repair_wide_written_bytes: u64,
    pub repair_wide_primary_read_bytes: u64,
    pub repair_wide_mirror_read_bytes: u64,
    pub charges_created: u64,
    pub charges_repaired_mirror: u64,
    pub charges_written_bytes: u64,
    pub charges_shared_missing_case: u64,
    pub charges_shared_corrupt_case: u64,
    pub charges_shared_read_bytes: u64,
    pub charges_separate_read_bytes: u64,
    pub charges_saved_bytes: u64,
    pub refuse_denied: u64,
    pub refuse_written_bytes: u64,
    pub refuse_repairs: u64,
    pub refuse_overlap: u64,
    pub refuse_older: u64,
    pub refuse_malformed: u64,
    pub refusals: u64,
    pub answers_checks: u64,
    pub answers_matches: u64,
    pub answers_audit_transactions: u64,
    pub answers_audit_events: u64,
    pub answers_controls: u64,
    pub answers_modes: u64,
    pub answers_durable_through: u64,
    pub answers_accounting: u64,
}

fn invalid() -> GoalError {
    GoalError::Invalid("inconsistent second-copy protection evidence".into())
}

pub(crate) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let Some(o) = observation else {
        return if passed { Err(invalid()) } else { Ok(()) };
    };
    let b = o.external_bytes;
    let s = o.first_range_bytes;
    let two = o.first_two_ranges_bytes;
    let b2 = b.checked_mul(2);
    let b4 = b.checked_mul(4);
    let two2 = two.checked_mul(2);
    let two3 = two.checked_mul(3);
    let fast_primary = b.checked_mul(o.protect_passes);
    let fast_checked = SEALED_RANGES.checked_mul(o.protect_passes);
    let healthy_reads = b2.and_then(|n| n.checked_mul(o.healthy_passes));
    let healthy_checked = SEALED_RANGES.checked_mul(o.healthy_passes);
    let restart_reads = b2.and_then(|n| n.checked_mul(o.restart_passes));
    let extra = o.recover_passes.saturating_sub(3);
    let extra_reads = b.checked_mul(extra);
    let recover_primary = b
        .checked_mul(3)
        .and_then(|base| extra_reads.and_then(|e| base.checked_add(e)));
    let recover_mirror = b4.and_then(|base| extra_reads.and_then(|e| base.checked_add(e)));
    let partial_reads = s.checked_mul(o.partial_checked_ranges);
    let ok = passed
        && (1..=SEALED_RANGES * 9 * 1024 * 1024).contains(&b)
        && two > 0
        && s > 0
        && s < two
        && two < b
        && o.rows == ROWS as u64
        && o.external_through == SEALED
        && o.external_ranges == SEALED_RANGES
        && o.mirror_ms == MIRROR_MS
        && o.admission_disabled == 1
        && o.admission_explicit == 1
        && o.admission_default == 1
        && o.admission_modes == 3
        && o.protect_first_created == 1
        && o.protect_first_written_bytes == s
        && o.protect_first_read_bytes == s.saturating_mul(2)
        && o.protect_passes >= 1
        && o.protect_created == SEALED_RANGES - 1
        && o.protect_written_bytes == b - s
        && fast_primary == Some(o.protect_primary_read_bytes)
        && fast_primary == Some(o.protect_mirror_read_bytes)
        && fast_checked == Some(o.protect_checked_ranges)
        && o.protect_inventory_matches == 1
        && o.healthy_passes > 0
        && healthy_reads == Some(o.healthy_read_bytes)
        && healthy_checked == Some(o.healthy_checked_ranges)
        && o.healthy_written_bytes == 0
        && o.partial_through == FIRST
        && o.partial_ranges == 1
        && o.partial_bytes == s
        && o.partial_checked_ranges >= 1
        && partial_reads == Some(o.partial_primary_read_bytes)
        && partial_reads == Some(o.partial_mirror_read_bytes)
        && o.partial_passes == 0
        && o.partial_limited == 1
        && o.partial_pending == 1
        && o.partial_created == 1
        && o.partial_written_bytes == s
        && o.partial_rechecks >= 1
        && o.partial_recheck_written_bytes == 0
        && o.restart_passes >= 1
        && o.restart_created == 0
        && o.restart_repaired == 0
        && o.restart_written_bytes == 0
        && restart_reads == Some(o.restart_read_bytes)
        && o.restart_inventory_matches == 1
        && o.restart_immediate == 1
        && o.paused_tier_through == SEALED
        && o.paused_tier_moves == 0
        && o.paused_mirror_created == SEALED_RANGES
        && o.paused_mirror_through == SEALED
        && o.paused_answers == 1
        && o.recover_cases == 3
        && o.recover_created == SEALED_RANGES
        && o.recover_repaired_primary == SEALED_RANGES - 2
        && o.recover_repaired_mirror == SEALED_RANGES + 2
        && o.recover_written_bytes == b.saturating_mul(3)
        && o.recover_passes >= 3
        && recover_primary == Some(o.recover_primary_read_bytes)
        && recover_mirror == Some(o.recover_mirror_read_bytes)
        && o.repair_pages == 4
        && o.repair_checked_ranges == SEALED_RANGES
        && o.repair_created == 0
        && o.repair_repaired_primary == SEALED_RANGES
        && o.repair_repaired_mirror == 0
        && o.repair_written_bytes == b
        && o.repair_primary_read_bytes == b2.unwrap_or(u64::MAX)
        && o.repair_mirror_read_bytes == b
        && o.repair_finished == 1
        && o.repair_usage_refusals == 3
        && o.repair_missing_written_bytes == b
        && o.repair_missing_primary_read_bytes == b
        && o.repair_missing_mirror_read_bytes == b
        && o.repair_wide_checked == 2
        && o.repair_wide_written_bytes == two
        && o.repair_wide_primary_read_bytes == two2.unwrap_or(u64::MAX)
        && o.repair_wide_mirror_read_bytes == two
        && o.charges_created == 2
        && o.charges_repaired_mirror == 2
        && o.charges_written_bytes == two2.unwrap_or(u64::MAX)
        && o.charges_shared_missing_case == b2.unwrap_or(u64::MAX)
        && o.charges_shared_corrupt_case == b2.and_then(|b| b.checked_add(two)).unwrap_or(u64::MAX)
        && o.charges_shared_read_bytes == b4.and_then(|b| b.checked_add(two)).unwrap_or(u64::MAX)
        && o.charges_separate_read_bytes
            == two3
                .and_then(|t| b4.and_then(|b| b.checked_add(t)))
                .unwrap_or(u64::MAX)
        && o.charges_saved_bytes == two2.unwrap_or(u64::MAX)
        && o.refuse_denied == 1
        && o.refuse_written_bytes == 0
        && o.refuse_repairs == 0
        && o.refuse_overlap == 1
        && o.refuse_older == 1
        && o.refuse_malformed == 1
        && o.refusals == 5
        && o.answers_checks == 27
        && o.answers_matches == o.answers_checks
        && o.answers_audit_transactions == SEALED
        && o.answers_audit_events == SEALED
        && o.answers_controls == 2
        && o.answers_modes == 3
        && o.answers_durable_through == SEALED
        && o.answers_accounting == 1;
    if !ok {
        return Err(invalid());
    }
    Ok(())
}

/// A measured observation with fixture-sized objects.
#[cfg(test)]
pub(crate) fn fixture() -> Observation {
    let b = 10_240u64;
    let s = 2_048u64;
    let two = 4_800u64;
    Observation {
        rows: ROWS as u64,
        external_through: SEALED,
        external_ranges: SEALED_RANGES,
        external_bytes: b,
        mirror_ms: MIRROR_MS,
        first_range_bytes: s,
        first_two_ranges_bytes: two,
        admission_disabled: 1,
        admission_explicit: 1,
        admission_default: 1,
        admission_modes: 3,
        protect_first_created: 1,
        protect_first_written_bytes: s,
        protect_first_read_bytes: s * 2,
        protect_passes: 1,
        protect_created: SEALED_RANGES - 1,
        protect_written_bytes: b - s,
        protect_primary_read_bytes: b,
        protect_mirror_read_bytes: b,
        protect_checked_ranges: SEALED_RANGES,
        protect_inventory_matches: 1,
        healthy_passes: 2,
        healthy_checked_ranges: SEALED_RANGES * 2,
        healthy_read_bytes: b * 4,
        healthy_written_bytes: 0,
        partial_through: FIRST,
        partial_ranges: 1,
        partial_bytes: s,
        partial_checked_ranges: 3,
        partial_passes: 0,
        partial_limited: 1,
        partial_pending: 1,
        partial_created: 1,
        partial_written_bytes: s,
        partial_primary_read_bytes: s * 3,
        partial_mirror_read_bytes: s * 3,
        partial_rechecks: 2,
        partial_recheck_written_bytes: 0,
        restart_passes: 1,
        restart_created: 0,
        restart_repaired: 0,
        restart_written_bytes: 0,
        restart_read_bytes: b * 2,
        restart_inventory_matches: 1,
        restart_immediate: 1,
        paused_tier_through: SEALED,
        paused_tier_moves: 0,
        paused_mirror_created: SEALED_RANGES,
        paused_mirror_through: SEALED,
        paused_answers: 1,
        recover_cases: 3,
        recover_created: SEALED_RANGES,
        recover_repaired_primary: SEALED_RANGES - 2,
        recover_repaired_mirror: SEALED_RANGES + 2,
        recover_written_bytes: b * 3,
        recover_primary_read_bytes: b * 3,
        recover_mirror_read_bytes: b * 4,
        recover_passes: 3,
        repair_pages: 4,
        repair_checked_ranges: SEALED_RANGES,
        repair_created: 0,
        repair_repaired_primary: SEALED_RANGES,
        repair_repaired_mirror: 0,
        repair_written_bytes: b,
        repair_primary_read_bytes: b * 2,
        repair_mirror_read_bytes: b,
        repair_finished: 1,
        repair_usage_refusals: 3,
        repair_missing_written_bytes: b,
        repair_missing_primary_read_bytes: b,
        repair_missing_mirror_read_bytes: b,
        repair_wide_checked: 2,
        repair_wide_written_bytes: two,
        repair_wide_primary_read_bytes: two * 2,
        repair_wide_mirror_read_bytes: two,
        charges_created: 2,
        charges_repaired_mirror: 2,
        charges_written_bytes: two * 2,
        charges_shared_missing_case: b * 2,
        charges_shared_corrupt_case: b * 2 + two,
        charges_shared_read_bytes: b * 4 + two,
        charges_separate_read_bytes: b * 4 + two * 3,
        charges_saved_bytes: two * 2,
        refuse_denied: 1,
        refuse_written_bytes: 0,
        refuse_repairs: 0,
        refuse_overlap: 1,
        refuse_older: 1,
        refuse_malformed: 1,
        refusals: 5,
        answers_checks: 27,
        answers_matches: 27,
        answers_audit_transactions: SEALED,
        answers_audit_events: SEALED,
        answers_controls: 2,
        answers_modes: 3,
        answers_durable_through: SEALED,
        answers_accounting: 1,
    }
}

/// The offline page bounds are part of the operator contract.
#[cfg(test)]
pub(crate) fn page(checked: u64) -> bool {
    (PAGE_MIN..=PAGE_MAX).contains(&checked)
}
