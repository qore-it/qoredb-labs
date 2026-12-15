//! The validated observation of the opt-in rotated triplicate pool.
use super::{MEMBERS, REPLICAS, ensure};
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

/// The validated observation of the opt-in rotated triplicate pool. Its
/// `external_bytes` is exactly the earlier frame inventory's tier bytes.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    pub rows: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub first_range_bytes: u64,
    pub range_bytes: [u64; 4],
    pub admission_enabled: u64,
    pub admission_disabled: u64,
    pub admission_degraded: u64,
    pub admission_refusals: u64,
    pub admission_missing_dirs: u64,
    pub placement_slots: u64,
    pub placement_copies: u64,
    pub placement_exact: u64,
    pub placement_siblings: u64,
    pub pool_created: u64,
    pub pool_reused: u64,
    pub pool_written_bytes: u64,
    pub pool_readback_bytes: u64,
    pub read_once: u64,
    pub read_verified: u64,
    pub read_attempts: u64,
    pub read_failovers: u64,
    pub read_corrupt: u64,
    pub read_missing: u64,
    pub read_bytes: u64,
    pub read_rejected_bytes: u64,
    pub read_refusals: u64,
    pub loss_cases: u64,
    pub loss_answers: u64,
    pub loss_failovers: u64,
    pub loss_survivor_masks: [u8; 6],
    pub lookups_per_case: u64,
    pub loss_missing: u64,
    pub loss_refused_cases: u64,
    pub loss_refused_answers: u64,
    pub recover_pages: u64,
    pub recover_scanned: u64,
    pub recover_selected: u64,
    pub recover_selected_bytes: u64,
    pub recover_source_bytes: u64,
    pub recover_created: u64,
    pub recover_repaired: u64,
    pub recover_read_bytes: u64,
    pub recover_written_bytes: u64,
    pub recover_readback_bytes: u64,
    pub recover_rechecks: u64,
    pub recover_recheck_written_bytes: u64,
    pub recover_member: u64,
    pub recover_members: u64,
    pub recover_member_written_bytes: u64,
    pub recover_refusals: u64,
    pub answers_checks: u64,
    pub answers_matches: u64,
    pub answers_audit_transactions: u64,
    pub answers_audit_events: u64,
}

pub(crate) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let Some(o) = observation else {
        return ensure(!passed, "the pool audit passed without its observation");
    };
    let b = o.external_bytes;
    let s = o.first_range_bytes;
    let ranges = o.external_ranges;
    let replicas = u64::from(REPLICAS);
    ensure(
        passed
            && o.rows == crate::check_store::tier::ROWS as u64
            && o.external_through == crate::check_store::tier::SEALED
            && o.external_ranges == crate::check_store::tier::SEALED_RANGES
            && (1..=ranges * 9 * 1024 * 1024).contains(&b)
            && s > 0
            && s < b
            && o.range_bytes[0] == s
            && o.range_bytes.iter().all(|&n| n > 0 && n <= 9 * 1024 * 1024)
            && o.range_bytes.iter().sum::<u64>() == b
            && o.admission_enabled == 1
            && o.admission_disabled == 1
            && o.admission_degraded == 1
            && o.admission_refusals == 4
            && o.admission_missing_dirs == 4,
        "the pool prefix, admission or degraded-open evidence disagrees",
    )?;
    ensure(
        o.placement_slots == u64::from(MEMBERS)
            && o.placement_copies == ranges * replicas
            && o.placement_exact == ranges * replicas
            && o.placement_siblings == 0
            && o.pool_reused == 0
            && o.pool_created == ranges * replicas
            && o.pool_written_bytes == b * replicas
            && o.pool_readback_bytes == b * replicas,
        "the independent placement or copy charges disagree",
    )?;
    ensure(
        o.read_once == 1
            && o.read_verified == 1
            && o.read_attempts == 2
            && o.read_failovers == 1
            && o.read_corrupt == 1
            && o.read_missing == 0
            && o.read_rejected_bytes == s
            && o.read_bytes == 2 * s
            && o.read_refusals == 4,
        "a damaged replica did not retry the same expected object exactly once",
    )?;
    ensure(
        o.loss_cases == 6
            && o.loss_answers == 6 * 27
            && (1..=1024).contains(&o.lookups_per_case)
            && o.loss_failovers == 3 * o.lookups_per_case
            && o.loss_missing == 4 * o.lookups_per_case
            && o.loss_survivor_masks == [240, 204, 60, 195, 51, 15]
            && o.loss_refused_cases == 2
            && o.loss_refused_answers == 0,
        "pair loss was not served from the surviving assignment or failed closed",
    )?;
    ensure(
        o.recover_pages == 11
            && o.recover_members == u64::from(MEMBERS)
            && o.recover_member < u64::from(MEMBERS)
            && o.recover_scanned == o.recover_selected
            && o.recover_selected == ranges
            && o.recover_selected_bytes == b
            && o.recover_source_bytes == b
            && o.recover_created == 4
            && o.recover_repaired == 1
            && o.recover_read_bytes == 6 * b - s - 3 * o.range_bytes[2]
            && o.recover_written_bytes == s + o.range_bytes[1] + 3 * o.range_bytes[2]
            && o.recover_readback_bytes == o.recover_written_bytes
            && o.recover_rechecks == 2
            && o.recover_recheck_written_bytes == 0
            && o.recover_member_written_bytes == s
            && o.recover_refusals == 5,
        "offline repair did not create, repair and recheck without rewriting",
    )?;
    ensure(
        o.answers_checks == 27
            && o.answers_matches == o.answers_checks
            && o.answers_audit_transactions == crate::check_store::tier::SEALED
            && o.answers_audit_events == crate::check_store::tier::SEALED,
        "the routed answers, audit or counts changed",
    )
}

/// The pool audit carries its own observation, every pool check claims it and
/// the object bytes are exactly the earlier frame inventory's tier bytes.
pub(crate) fn validate_recorded(
    passed: impl Fn(&str) -> bool,
    frame: Option<crate::check_store::tier_read::Observation>,
    pool: Option<Observation>,
) -> Result<(), GoalError> {
    validate(passed("tier.pool_audit"), pool)?;
    if let Some(o) = pool {
        ensure(
            crate::check_store::runner::service::POOL_CHECKS
                .iter()
                .all(|id| passed(id))
                && passed("tier.mirror_audit")
                && frame.is_some_and(|f| {
                    f.partial_bytes == o.first_range_bytes
                        && f.partial_bytes.checked_add(f.backfill_bytes) == Some(o.external_bytes)
                }),
            "pool evidence disagrees with its checks or frame inventory",
        )?;
    }
    Ok(())
}

/// A measured pool observation with fixture-sized objects.
#[cfg(test)]
pub(crate) fn fixture() -> Observation {
    let b = 10_240u64;
    let s = 2_048u64;
    let ranges = crate::check_store::tier::SEALED_RANGES;
    Observation {
        rows: crate::check_store::tier::ROWS as u64,
        external_through: crate::check_store::tier::SEALED,
        external_ranges: ranges,
        external_bytes: b,
        first_range_bytes: s,
        range_bytes: [s, 2752, 2344, 3096],
        admission_enabled: 1,
        admission_disabled: 1,
        admission_degraded: 1,
        admission_refusals: 4,
        admission_missing_dirs: 4,
        placement_slots: u64::from(MEMBERS),
        placement_copies: ranges * u64::from(REPLICAS),
        placement_exact: ranges * u64::from(REPLICAS),
        placement_siblings: 0,
        pool_created: ranges * u64::from(REPLICAS),
        pool_reused: 0,
        pool_written_bytes: b * u64::from(REPLICAS),
        pool_readback_bytes: b * u64::from(REPLICAS),
        read_once: 1,
        read_verified: 1,
        read_attempts: 2,
        read_failovers: 1,
        read_corrupt: 1,
        read_missing: 0,
        read_bytes: 2 * s,
        read_rejected_bytes: s,
        read_refusals: 4,
        loss_cases: 6,
        loss_answers: 162,
        loss_failovers: 90,
        loss_survivor_masks: [240, 204, 60, 195, 51, 15],
        lookups_per_case: 30,
        loss_missing: 120,
        loss_refused_cases: 2,
        loss_refused_answers: 0,
        recover_pages: 11,
        recover_scanned: ranges,
        recover_selected: ranges,
        recover_selected_bytes: b,
        recover_source_bytes: b,
        recover_created: 4,
        recover_repaired: 1,
        recover_read_bytes: 6 * b - s - 3 * 2344,
        recover_written_bytes: 4800 + 3 * 2344,
        recover_readback_bytes: 4800 + 3 * 2344,
        recover_rechecks: 2,
        recover_recheck_written_bytes: 0,
        recover_member: 1,
        recover_members: u64::from(MEMBERS),
        recover_member_written_bytes: s,
        recover_refusals: 5,
        answers_checks: 27,
        answers_matches: 27,
        answers_audit_transactions: crate::check_store::tier::SEALED,
        answers_audit_events: crate::check_store::tier::SEALED,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{PAGE_DEFAULT, PAGE_MAX, page};
    use super::*;

    #[test]
    fn page_and_member_bounds_are_the_documented_ones() {
        assert!(page(PAGE_DEFAULT) && page(1) && page(PAGE_MAX));
        assert!(!page(0) && !page(PAGE_MAX + 1));
        assert_eq!(MEMBERS, 8);
        assert_eq!(REPLICAS, 3);
    }

    #[test]
    fn fixture_validates_and_round_trips() {
        let observation = fixture();
        validate(true, Some(observation)).unwrap();
        let text = serde_json::to_string(&observation).unwrap();
        let parsed: Observation = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed, observation);
        let mut forged = observation;
        forged.read_rejected_bytes += 1;
        assert!(validate(true, Some(forged)).is_err());
        assert!(validate(false, None).is_ok());
        assert!(validate(true, None).is_err());
    }
}
