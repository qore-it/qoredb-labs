//! The validated observation of the opt-in four-group coding.
use super::{PIECE_MAX, ROLES, piece};
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

/// The validated observation of the coded bindings. Its `external_bytes` is
/// exactly the earlier frame inventory's tier bytes.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    pub rows: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub range_bytes: [u64; 4],
    pub shard_bytes: [u64; 4],
    pub admission_enabled: u64,
    pub admission_disabled: u64,
    pub admission_degraded: u64,
    pub admission_refusals: u64,
    pub admission_missing_dirs: u64,
    pub seed_created: u64,
    pub seed_written_bytes: u64,
    pub seed_readback_bytes: u64,
    pub seed_source_bytes: u64,
    pub seed_shards: u64,
    pub seed_pairs: u64,
    pub placement_created: u64,
    pub placement_reused: u64,
    pub placement_written_bytes: u64,
    pub placement_readback_bytes: u64,
    pub placement_shards: u64,
    pub placement_exact: u64,
    pub placement_siblings: u64,
    pub first_range_bytes: u64,
    pub first_shard_bytes: u64,
    pub read_once: u64,
    pub read_verified: u64,
    pub read_shards: u64,
    pub read_pair_checks: u64,
    pub read_pair_rejections: u64,
    pub read_bytes: u64,
    pub read_slot_bytes: [u64; 8],
    pub loss_cases: u64,
    pub loss_probes: u64,
    pub loss_reads: u64,
    pub loss_pairs: u64,
    pub loss_missing: u64,
    pub loss_bytes: u64,
    pub loss_survivors: [u8; 6],
    pub loss_refused_cases: u64,
    pub failover_reads: u64,
    pub failover_pairs: u64,
    pub failover_rejections: u64,
    pub failover_bytes: u64,
    pub failover_verified: u64,
    pub invalid_lengths: u64,
    pub missing_pieces: u64,
    pub exhaustion_refusals: u64,
    pub repair_pages: u64,
    pub repair_group: u8,
    pub repair_withhold: u8,
    pub repair_created: u64,
    pub repair_written_bytes: u64,
    pub repair_readback_bytes: u64,
    pub repair_read_bytes: u64,
    pub repair_pairs: u64,
    pub repair_rejections: u64,
    pub repair_scrub_reads: u64,
    pub repair_scrub_written: u64,
    pub repair_rechecks: u64,
    pub repair_recheck_written: u64,
    pub repair_source_created: u64,
    pub repair_source_repaired: u64,
    pub repair_source_bytes: u64,
    pub repair_source_written: u64,
    pub repair_refusals: u64,
    pub backup_answers: u64,
    pub restored_head: u64,
    pub restored_answers: u64,
    pub switch_answers: u64,
    pub answers_checks: u64,
    pub answers_matches: u64,
    pub answers_audit_transactions: u64,
    pub answers_audit_events: u64,
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent coded groups: {why}"))
}

/// Half-spans per sealed range and the byte sums every counter is checked against.
fn sums(o: &Observation) -> (u64, u64) {
    let h = o.shard_bytes.iter().sum::<u64>();
    let [s0, s1, s2, s3] = o.shard_bytes;
    (h, 3 * s0 + 2 * s1 + 2 * s2 + 4 * s3)
}

pub(crate) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let Some(o) = observation else {
        return ensure(!passed, "the coded audit passed without its observation");
    };
    let b = o.external_bytes;
    let ranges = o.external_ranges;
    ensure(
        passed
            && o.rows == crate::check_store::tier::ROWS as u64
            && o.external_through == crate::check_store::tier::SEALED
            && o.external_ranges == crate::check_store::tier::SEALED_RANGES
            && (1..=ranges * 9 * 1024 * 1024).contains(&b)
            && o.range_bytes.iter().all(|&n| n > 0 && n <= 9 * 1024 * 1024)
            && o.range_bytes.iter().sum::<u64>() == b
            && o.shard_bytes == o.range_bytes.map(piece)
            && o.shard_bytes.iter().all(|&n| n > 0 && n <= PIECE_MAX)
            && o.first_range_bytes == o.range_bytes[0]
            && o.first_shard_bytes == o.shard_bytes[0]
            && o.admission_enabled == 1
            && o.admission_disabled == 1
            && o.admission_degraded == 1
            && o.admission_refusals == 6
            && o.admission_missing_dirs == 4,
        "the coded prefix, admission or degraded-open evidence disagrees",
    )?;
    let shards = ranges * u64::from(ROLES);
    let (h, failover) = sums(&o);
    ensure(
        o.seed_created == shards
            && o.seed_shards == shards
            && o.seed_written_bytes == h * u64::from(ROLES)
            && o.seed_readback_bytes == o.seed_written_bytes
            && o.seed_source_bytes == b
            && o.seed_pairs == 0
            && o.placement_created == shards
            && o.placement_reused == 0
            && o.placement_written_bytes == h * u64::from(ROLES)
            && o.placement_readback_bytes == o.placement_written_bytes
            && o.placement_shards == shards
            && o.placement_exact == shards
            && o.placement_siblings == 0,
        "the legacy source seed or the live shard placement disagrees",
    )?;
    ensure(
        o.read_once == 1
            && o.read_verified == 1
            && o.read_shards == 2
            && o.read_pair_checks == 1
            && o.read_pair_rejections == 0
            && o.read_bytes == 2 * o.first_shard_bytes
            && o.read_slot_bytes.iter().filter(|bytes| **bytes > 0).count() == 2
            && o.read_slot_bytes
                .iter()
                .all(|bytes| *bytes == 0 || *bytes == o.first_shard_bytes),
        "one healthy coded fetch did not read and charge exactly two pieces",
    )?;
    ensure(
        o.loss_cases == 6
            && o.loss_probes == 6 * ranges
            && o.loss_reads == 2 * o.loss_probes
            && o.loss_pairs == o.loss_probes
            && o.loss_missing == super::loss_consulted() * ranges
            && o.loss_bytes == 12 * h
            && o.loss_survivors == [12, 10, 6, 9, 5, 3]
            && o.loss_refused_cases == 2,
        "two surviving coded groups did not answer every object or fail closed",
    )?;
    ensure(
        o.failover_reads == 11
            && o.failover_pairs == 11
            && o.failover_rejections == 7
            && o.failover_verified == 4
            && o.failover_bytes == failover
            && o.invalid_lengths == 1
            && o.missing_pieces == 1
            && o.exhaustion_refusals == 2,
        "the corrupt, short, missing or exhausted coded pieces were not charged",
    )?;
    ensure(
        o.repair_pages == 4
            && o.repair_group == 0
            && o.repair_withhold == 1
            && o.repair_created == ranges
            && o.repair_written_bytes == h
            && o.repair_readback_bytes == h
            && o.repair_read_bytes == 2 * h
            && o.repair_pairs == ranges
            && o.repair_rejections == 0
            && o.repair_scrub_reads == h * u64::from(ROLES)
            && o.repair_scrub_written == 0
            && o.repair_rechecks == 2
            && o.repair_recheck_written == 0
            && o.repair_source_created == 2
            && o.repair_source_repaired == 1
            && o.repair_source_bytes == b
            && o.repair_source_written == 2 * o.shard_bytes[1] + o.shard_bytes[2]
            && o.repair_refusals == 7,
        "offline repair did not read two donors once, rewrite only the target or recheck",
    )?;
    ensure(
        o.backup_answers == 27
            && o.restored_head == crate::check_store::tier::SEALED
            && o.restored_answers == 27
            && o.switch_answers == 27
            && o.answers_checks == 27
            && o.answers_matches == o.answers_checks
            && o.answers_audit_transactions == crate::check_store::tier::SEALED
            && o.answers_audit_events == crate::check_store::tier::SEALED,
        "the coded backup, the switched binding or the routed answers changed",
    )
}

/// The coded audit carries its own observation, every coded check claims it and
/// the object bytes are exactly the earlier frame inventory's tier bytes.
pub(crate) fn validate_recorded(
    passed: impl Fn(&str) -> bool,
    frame: Option<crate::check_store::tier_read::Observation>,
    pool: Option<crate::check_store::tier_pool::Observation>,
    donors: Option<crate::check_store::donors::Observation>,
    code: Option<Observation>,
) -> Result<(), GoalError> {
    validate(passed("tier.code_audit"), code)?;
    if let Some(o) = code {
        let prefix = donors
            .ok_or_else(|| invalid("missing donor inventory"))?
            .digest_prefixes[0];
        let mut digest = [0; 32];
        digest[..2].copy_from_slice(&prefix);
        let mut expected = [0; 8];
        for role in [0, 1] {
            expected[usize::from(super::role_slot(&digest, role))] = o.first_shard_bytes;
        }
        ensure(
            crate::check_store::runner::service::CODE_CHECKS
                .iter()
                .all(|id| passed(id))
                && passed("tier.mirror_audit")
                && passed("tier.pool_donor_second")
                && pool.is_some_and(|p| p.range_bytes == o.range_bytes)
                && o.read_slot_bytes == expected
                && frame.is_some_and(|f| {
                    f.partial_bytes == o.first_range_bytes
                        && f.partial_bytes.checked_add(f.backfill_bytes) == Some(o.external_bytes)
                }),
            "coded evidence disagrees with its checks or frame inventory",
        )?;
    }
    Ok(())
}

/// A measured coded observation with fixture-sized objects.
#[cfg(test)]
pub(crate) fn fixture() -> Observation {
    let b = 10_240u64;
    let range_bytes = [2048u64, 2752, 2344, 3096];
    let shard_bytes = range_bytes.map(piece);
    let h = shard_bytes.iter().sum::<u64>();
    Observation {
        rows: crate::check_store::tier::ROWS as u64,
        external_through: crate::check_store::tier::SEALED,
        external_ranges: crate::check_store::tier::SEALED_RANGES,
        external_bytes: b,
        range_bytes,
        shard_bytes,
        admission_enabled: 1,
        admission_disabled: 1,
        admission_degraded: 1,
        admission_refusals: 6,
        admission_missing_dirs: 4,
        seed_created: 16,
        seed_written_bytes: 4 * h,
        seed_readback_bytes: 4 * h,
        seed_source_bytes: b,
        seed_shards: 16,
        seed_pairs: 0,
        placement_created: 16,
        placement_reused: 0,
        placement_written_bytes: 4 * h,
        placement_readback_bytes: 4 * h,
        placement_shards: 16,
        placement_exact: 16,
        placement_siblings: 0,
        first_range_bytes: range_bytes[0],
        first_shard_bytes: shard_bytes[0],
        read_once: 1,
        read_verified: 1,
        read_shards: 2,
        read_pair_checks: 1,
        read_pair_rejections: 0,
        read_bytes: 2 * shard_bytes[0],
        read_slot_bytes: [0, shard_bytes[0], shard_bytes[0], 0, 0, 0, 0, 0],
        loss_cases: 6,
        loss_probes: 24,
        loss_reads: 48,
        loss_pairs: 24,
        loss_missing: 32,
        loss_bytes: 12 * h,
        loss_survivors: [12, 10, 6, 9, 5, 3],
        loss_refused_cases: 2,
        failover_reads: 11,
        failover_pairs: 11,
        failover_rejections: 7,
        failover_bytes: 3 * shard_bytes[0]
            + 2 * shard_bytes[1]
            + 2 * shard_bytes[2]
            + 4 * shard_bytes[3],
        failover_verified: 4,
        invalid_lengths: 1,
        missing_pieces: 1,
        exhaustion_refusals: 2,
        repair_pages: 4,
        repair_group: 0,
        repair_withhold: 1,
        repair_created: 4,
        repair_written_bytes: h,
        repair_readback_bytes: h,
        repair_read_bytes: 2 * h,
        repair_pairs: 4,
        repair_rejections: 0,
        repair_scrub_reads: 4 * h,
        repair_scrub_written: 0,
        repair_rechecks: 2,
        repair_recheck_written: 0,
        repair_source_created: 2,
        repair_source_repaired: 1,
        repair_source_bytes: b,
        repair_source_written: 2 * shard_bytes[1] + shard_bytes[2],
        repair_refusals: 7,
        backup_answers: 27,
        restored_head: 12,
        restored_answers: 27,
        switch_answers: 27,
        answers_checks: 27,
        answers_matches: 27,
        answers_audit_transactions: 12,
        answers_audit_events: 12,
    }
}
