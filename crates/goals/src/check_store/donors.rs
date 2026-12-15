//! Balanced donor selection for offline member repair: only assigned slots may
//! donate, prior loads steer the choice and every body read is charged.
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

pub(crate) const CHECKS: &[&str] = &["tier.pool_balanced", "tier.pool_donor_second"];

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent balanced donor evidence: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

/// `donor_load` includes prior hints and both charged attempts on failover.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    pub digest_prefixes: [[u8; 2]; 4],
    pub member: u8,
    pub selected_ranges: u64,
    pub selected_bytes: u64,
    pub lost_bytes: u64,
    pub first_donor: u8,
    pub second_donor: u8,
    pub balanced_donor: u8,
    pub balanced_bytes: u64,
    pub default_donor: u8,
    pub default_bytes: u64,
    pub donor_load: [u64; 8],
    pub second_selected: u8,
    pub second_bytes: u64,
    pub skipped_bytes: u64,
    pub bad_donor: u8,
    pub bad_bytes: u64,
    pub failover_donor: u8,
    pub failover_bytes: u64,
    pub unassigned_reads: u64,
    pub refusals: u64,
}

pub(crate) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let Some(o) = observation else {
        return ensure(!passed, "the donor audit passed without its observation");
    };
    let placed = assignments(o.digest_prefixes);
    ensure(
        passed
            && placed[0] == [o.member, o.first_donor, o.second_donor]
            && o.selected_ranges
                == placed
                    .iter()
                    .filter(|slots| slots.contains(&o.member))
                    .count() as u64
            && (1..=9 * 1024 * 1024).contains(&o.lost_bytes)
            && o.selected_bytes <= o.selected_ranges * 9 * 1024 * 1024
            && o.selected_bytes >= o.lost_bytes,
        "the target, its two assigned donors or the selected page disagree",
    )?;
    ensure(
        o.balanced_donor == o.first_donor
            && o.balanced_bytes == o.lost_bytes
            && o.default_donor == o.first_donor
            && o.default_bytes == o.lost_bytes,
        "balanced or default selection did not prefer the first placed donor",
    )?;
    let load = |slot: u8| o.donor_load[usize::from(slot)];
    ensure(
        o.lost_bytes.checked_mul(2).and_then(|n| n.checked_add(1)) == Some(load(o.first_donor))
            && o.lost_bytes.checked_mul(2) == Some(load(o.second_donor))
            && o.donor_load.iter().enumerate().all(|(slot, bytes)| {
                slot == usize::from(o.first_donor)
                    || slot == usize::from(o.second_donor)
                    || *bytes == 0
            })
            && o.second_selected == o.second_donor
            && o.second_bytes == o.lost_bytes
            && o.skipped_bytes == 0,
        "the prior load did not force the lower-read second donor",
    )?;
    ensure(
        o.bad_donor == o.second_donor
            && o.bad_bytes == o.lost_bytes
            && o.failover_donor == o.first_donor
            && o.failover_bytes == o.lost_bytes
            && o.unassigned_reads == 0
            && o.refusals == 3,
        "a bad donor body was not charged, failed over or fenced",
    )
}

fn assignments(prefixes: [[u8; 2]; 4]) -> [[u8; 3]; 4] {
    prefixes.map(|prefix| {
        let mut digest = [0; 32];
        digest[..2].copy_from_slice(&prefix);
        super::tier_pool::slots(&digest)
    })
}

pub(crate) fn validate_recorded(
    passed: impl Fn(&str) -> bool,
    pool: Option<super::tier_pool::Observation>,
    observation: Option<Observation>,
) -> Result<(), GoalError> {
    validate(passed(CHECKS[1]), observation)?;
    let Some(o) = observation else {
        return Ok(());
    };
    let pool = pool.ok_or_else(|| invalid("donor page lacks a verified pool inventory"))?;
    let selected = assignments(o.digest_prefixes)
        .iter()
        .zip(pool.range_bytes)
        .filter(|(slots, _)| slots.contains(&o.member))
        .try_fold(0u64, |sum, (_, bytes)| sum.checked_add(bytes));
    ensure(
        passed(CHECKS[0])
            && passed("tier.pool_audit")
            && pool.first_range_bytes == o.lost_bytes
            && pool.recover_member == u64::from(o.member)
            && selected == Some(o.selected_bytes),
        "donor evidence disagrees with its checks or pool inventory",
    )
}

#[cfg(test)]
pub(crate) fn fixture() -> Observation {
    Observation {
        digest_prefixes: [[0, 1], [1, 0], [3, 1], [2, 0]],
        member: 1,
        selected_ranges: 2,
        selected_bytes: 4_392,
        lost_bytes: 2_048,
        first_donor: 2,
        second_donor: 4,
        balanced_donor: 2,
        balanced_bytes: 2_048,
        default_donor: 2,
        default_bytes: 2_048,
        donor_load: [0, 0, 4_097, 0, 4_096, 0, 0, 0],
        second_selected: 4,
        second_bytes: 2_048,
        skipped_bytes: 0,
        bad_donor: 4,
        bad_bytes: 2_048,
        failover_donor: 2,
        failover_bytes: 2_048,
        unassigned_reads: 0,
        refusals: 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_recorded_shape_passes_and_each_choice_is_checked() {
        validate(true, Some(fixture())).expect("valid observation");
        assert!(validate(true, None).is_err());
        validate(false, None).expect("a failed run needs no evidence");
        let base = fixture();
        let mut cases: Vec<Observation> = Vec::new();
        let mut edit = |change: &dyn Fn(&mut Observation)| {
            let mut value = base;
            change(&mut value);
            cases.push(value);
        };
        edit(&|o| o.member = 8);
        edit(&|o| o.first_donor = o.member);
        edit(&|o| o.second_donor = o.first_donor);
        edit(&|o| o.selected_ranges = 0);
        edit(&|o| o.lost_bytes = 0);
        edit(&|o| o.digest_prefixes[0][0] ^= 1);
        edit(&|o| {
            o.lost_bytes = u64::MAX;
            o.selected_bytes = u64::MAX;
            o.balanced_bytes = u64::MAX;
            o.default_bytes = u64::MAX;
        });
        edit(&|o| o.selected_bytes = 0);
        edit(&|o| o.balanced_donor = o.second_donor);
        edit(&|o| o.balanced_bytes -= 1);
        edit(&|o| o.default_donor = o.second_donor);
        edit(&|o| o.donor_load[2] = 2 * o.lost_bytes);
        edit(&|o| o.donor_load[4] = 2 * o.lost_bytes + 2);
        edit(&|o| o.donor_load[7] = 1);
        edit(&|o| o.second_selected = o.first_donor);
        edit(&|o| o.second_bytes -= 1);
        edit(&|o| o.skipped_bytes = 1);
        edit(&|o| o.bad_donor = o.first_donor);
        edit(&|o| o.bad_bytes -= 1);
        edit(&|o| o.failover_donor = o.second_donor);
        edit(&|o| o.failover_bytes -= 1);
        edit(&|o| o.unassigned_reads = 1);
        edit(&|o| o.refusals = 1);
        for (index, case) in cases.iter().enumerate() {
            assert!(
                validate(true, Some(*case)).is_err(),
                "forgery {index} was accepted"
            );
        }
        let pool = Some(super::super::tier_pool::fixture());
        assert!(validate_recorded(|_| true, pool, Some(base)).is_ok());
        assert!(validate_recorded(|_| true, None, Some(base)).is_err());
        assert!(validate_recorded(|_| true, pool, None).is_err());
        assert!(validate_recorded(|id| id == CHECKS[0], pool, None).is_ok());
        assert!(validate_recorded(|id| id == CHECKS[1], pool, None).is_err());
        assert!(validate_recorded(|_| false, pool, Some(base)).is_err());
        let mut forged = base;
        forged.selected_bytes += 1;
        assert!(validate_recorded(|_| true, pool, Some(forged)).is_err());
    }
}
