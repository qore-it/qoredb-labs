//! The one recorded coded observation assembled from the bounded probes.
use super::admission::Admission;
use super::backup::Backup;
use super::exhaustion::Exhaustion;
use super::failover::Charges;
use super::health::Health;
use super::pairs::Loss;
use super::repair::Repaired;
use super::seed::Seeded;
use super::{Fixture, Result, Run, evidence, fixture, invalid, tier_code};

/// Every bounded probe the coded audit records.
pub(super) struct Facts<'a> {
    pub admission: &'a Admission,
    pub seeded: &'a Seeded,
    pub live: &'a Health,
    pub loss: &'a Loss,
    pub charges: &'a Charges,
    pub exhaustion: &'a Exhaustion,
    pub repair: &'a Repaired,
    pub backup: &'a Backup,
}

pub(super) fn exercise(
    run: &mut Run<'_>,
    f: &Fixture,
    facts: &Facts<'_>,
) -> Result<tier_code::Observation> {
    let (admission, seeded) = (facts.admission, facts.seeded);
    let (live, loss, charges) = (facts.live, facts.loss, facts.charges);
    let (repair, backup) = (facts.repair, facts.backup);
    let audit = fixture::audit(run, &live.root, &live.dir)?;
    let range_bytes: [u64; 4] = fixture::sizes(f)
        .try_into()
        .map_err(|_| invalid("wrong coded inventory width"))?;
    let observation = tier_code::Observation {
        rows: evidence::ROWS as u64,
        external_through: evidence::SEALED,
        external_ranges: evidence::SEALED_RANGES,
        external_bytes: f.inventory.object_bytes,
        range_bytes,
        shard_bytes: fixture::shard_bytes(f),
        admission_enabled: admission.enabled,
        admission_disabled: admission.disabled,
        admission_degraded: admission.degraded,
        admission_refusals: admission.refusals,
        admission_missing_dirs: admission.missing_dirs,
        seed_created: seeded.created,
        seed_written_bytes: seeded.written,
        seed_readback_bytes: seeded.readback,
        seed_source_bytes: seeded.source,
        seed_shards: seeded.shards,
        seed_pairs: seeded.pairs,
        placement_created: live.created,
        placement_reused: live.reused,
        placement_written_bytes: live.written,
        placement_readback_bytes: live.readback,
        placement_shards: live.shards,
        placement_exact: live.exact,
        placement_siblings: 0,
        first_range_bytes: live.first,
        first_shard_bytes: live.first_shard,
        read_once: 1,
        read_verified: 1,
        read_shards: live.read_shards,
        read_pair_checks: live.read_pairs,
        read_pair_rejections: live.read_rejections,
        read_bytes: live.read_bytes,
        read_slot_bytes: live.read,
        loss_cases: loss.cases,
        loss_probes: loss.probes,
        loss_reads: loss.reads,
        loss_pairs: loss.pairs,
        loss_missing: loss.missing,
        loss_bytes: loss.bytes,
        loss_survivors: loss.survivors,
        loss_refused_cases: loss.refused_cases,
        failover_reads: charges.reads,
        failover_pairs: charges.pairs,
        failover_rejections: charges.rejections,
        failover_bytes: charges.bytes,
        failover_verified: charges.verified,
        invalid_lengths: charges.invalid,
        missing_pieces: charges.missing,
        exhaustion_refusals: facts.exhaustion.refusals,
        repair_pages: repair.pages,
        repair_group: repair.group,
        repair_withhold: repair.withhold,
        repair_created: repair.created,
        repair_written_bytes: repair.written,
        repair_readback_bytes: repair.readback,
        repair_read_bytes: repair.read,
        repair_pairs: repair.pairs,
        repair_rejections: repair.rejections,
        repair_scrub_reads: repair.scrub_reads,
        repair_scrub_written: repair.scrub_written,
        repair_rechecks: repair.rechecks,
        repair_recheck_written: repair.recheck_written,
        repair_source_created: repair.source_created,
        repair_source_repaired: repair.source_repaired,
        repair_source_bytes: repair.source_bytes,
        repair_source_written: repair.source_written,
        repair_refusals: repair.refusals,
        backup_answers: backup.answers,
        restored_head: backup.restored_head,
        restored_answers: backup.restored_answers,
        switch_answers: live.switch_answers,
        answers_checks: live.answers,
        answers_matches: live.answers,
        answers_audit_transactions: audit.0,
        answers_audit_events: audit.1,
    };
    tier_code::validate(true, Some(observation))?;
    Ok(observation)
}
