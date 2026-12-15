//! The one recorded pool observation assembled from the bounded probes.
use super::admission::Admission;
use super::charges::Charges;
use super::loss::Loss;
use super::placement::Built;
use super::recovery::Recovery;
use super::{Fixture, Result, Run, evidence, fixture, tier_pool};

pub(super) fn exercise(
    _run: &mut Run<'_>,
    f: &Fixture,
    admission: &Admission,
    built: &Built,
    loss: &Loss,
    charges: &Charges,
    recovery: &Recovery,
) -> Result<tier_pool::Observation> {
    let p = &built.facts;
    let observation = tier_pool::Observation {
        rows: evidence::ROWS as u64,
        external_through: evidence::SEALED,
        external_ranges: evidence::SEALED_RANGES,
        external_bytes: f.inventory.object_bytes,
        first_range_bytes: p.first,
        range_bytes: fixture::sizes(f)
            .try_into()
            .map_err(|_| super::invalid("wrong pool inventory width"))?,
        admission_enabled: admission.enabled,
        admission_disabled: admission.disabled,
        admission_degraded: admission.degraded,
        admission_refusals: admission.refusals,
        admission_missing_dirs: admission.missing_dirs,
        placement_slots: p.slots,
        placement_copies: p.copies,
        placement_exact: p.exact,
        placement_siblings: p.siblings,
        pool_created: p.created,
        pool_reused: p.reused,
        pool_written_bytes: p.written,
        pool_readback_bytes: p.readback,
        read_once: p.read_once,
        read_verified: charges.verified,
        read_attempts: charges.attempts,
        read_failovers: charges.failovers,
        read_corrupt: charges.corrupt,
        read_missing: charges.missing,
        read_bytes: charges.read_bytes,
        read_rejected_bytes: charges.rejected,
        read_refusals: charges.refusals,
        loss_cases: loss.cases,
        loss_answers: loss.answers,
        loss_failovers: loss.failovers,
        loss_survivor_masks: loss.masks,
        loss_missing: loss.missing,
        lookups_per_case: p.lookups,
        loss_refused_cases: loss.refused_cases,
        loss_refused_answers: loss.refused_answers,
        recover_pages: recovery.pages,
        recover_scanned: recovery.scanned,
        recover_selected: recovery.selected,
        recover_selected_bytes: recovery.selected_bytes,
        recover_source_bytes: recovery.source_bytes,
        recover_created: recovery.created,
        recover_repaired: recovery.repaired,
        recover_read_bytes: recovery.read_bytes,
        recover_written_bytes: recovery.written,
        recover_readback_bytes: recovery.readback,
        recover_rechecks: recovery.rechecks,
        recover_recheck_written_bytes: recovery.recheck_written,
        recover_member: recovery.member,
        recover_members: u64::from(tier_pool::MEMBERS),
        recover_member_written_bytes: recovery.member_written,
        recover_refusals: recovery.refusals,
        answers_checks: p.answers,
        answers_matches: p.answers,
        answers_audit_transactions: p.audit_transactions,
        answers_audit_events: p.audit_events,
    };
    tier_pool::validate(true, Some(observation))?;
    Ok(observation)
}
