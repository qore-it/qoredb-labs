//! Reprice measured layouts without charging the production control for overlay replay.
mod arithmetic;
mod report;

use arithmetic::{Result, add, fraction, invalid, mul, rate, scale, sets};
use report::{PROOF, RESULT_SCHEMA, Report, UTILIZATION};
use serde_json::{Value, json};

#[cfg(test)]
mod tests;

const ASSUMPTIONS: [&str; 12] = [
    "growth and scan payload rates are held at the report's measured four-group assessment; the prototype measures neither",
    "the control price is the checked bench-extent rescheduled rate, never a prototype replay",
    "each prototype bind pays full proof replay, the seal, measured fragments and the same marker and boundary-proof visits as the control",
    "one repair proof pass is already in the catalog bill; charge that pass once, separately from open replay",
    "repair reads k donors, writes one group and reads it back; healthy return after a fresh bind reads k groups",
    "point traffic is one measured pass; the held proof is one record per point shared across its k shard reads and the held visit is one marker per transaction",
    "a directed helper link carries at most one group per range, so floor <= peak <= group_bytes",
    "the interrupted case charges the discarded partial work including readback plus a second open inside the same repair window",
    "worker sets use the checked capacity floor at 80%; the repair floor uses the repair window and the restart floor the audit window, each for one service pass per logical sample",
    "equal equipment cost scales both budgets by groups/4 at unchanged unit prices",
    "allocated and map bytes are measured or estimated evidence, not a bandwidth price",
    "no qualification, deployment or cross-site topology effect follows from this sensitivity",
];

/// Measured facts about one coded media. Sizes are bytes per coded group.
#[derive(Clone, Copy, Debug)]
pub(super) struct Input {
    pub groups: usize,
    pub group_bytes: u64,
    pub peak_bytes: u64,
    pub point_bytes: u64,
    pub point_reads: u64,
    pub cold_record_bytes: u64,
    pub seal_bytes: u64,
    pub cold_read_bytes: u64,
    pub repair_record_bytes: u64,
    pub repair_us: u64,
    pub restart_us: u64,
    pub partial_repair_bytes: u64,
    pub allocated_bytes: u64,
    pub map_bytes: u64,
}

pub(super) fn assess(report: &Value, input: &Input) -> Result<Value> {
    let checked = Report::load(report)?;
    let groups = u64::try_from(input.groups).map_err(|_| {
        qoredb_goals::GoalError::Invalid("group count does not fit a byte count".into())
    })?;
    if !(4..=6).contains(&groups) {
        return invalid("matched coded media are 4/2, 5/3 and 6/4 only");
    }
    let required = groups - 2;
    let geometry = checked.geometry(required)?;
    let control = &checked.control;
    if input.group_bytes != geometry.group_bytes {
        return invalid(format!(
            "measured group of {} B differs from the {} B split",
            input.group_bytes, geometry.group_bytes
        ));
    }
    if input.peak_bytes < geometry.floor_bytes || input.peak_bytes > input.group_bytes {
        return invalid(format!(
            "measured helper link of {} B is outside the {}..={} B band",
            input.peak_bytes, geometry.floor_bytes, input.group_bytes
        ));
    }
    if input.point_bytes == 0 {
        return invalid("a point pass must read at least one shard byte");
    }
    if input.point_reads < mul(required, checked.transactions, "point reads")? {
        return invalid("a measured point pass must read k shards per transaction");
    }
    if input.point_bytes < input.point_reads {
        return invalid("point bytes are below one byte per shard read");
    }
    let proofs = mul(checked.lengths.len() as u64, PROOF, "range records")?;
    if input.cold_record_bytes != proofs
        || input.repair_record_bytes != proofs
        || input.seal_bytes == 0
        || input.cold_read_bytes == 0
    {
        return invalid("expected a complete proof walk, seal and boundary reads");
    }
    if input.repair_us == 0 || input.restart_us == 0 {
        return invalid("measured repair and restart time must be positive");
    }
    if input.map_bytes == 0 {
        return invalid("expected a materialised route map size");
    }
    let stored = mul(groups, input.group_bytes, "stored body")?;
    if input.allocated_bytes < stored {
        return invalid("measured footprint is below the coded body");
    }
    let return_body = mul(required, input.group_bytes, "return body")?;
    let cold = add(
        &[
            input.cold_record_bytes,
            input.cold_read_bytes,
            input.seal_bytes,
            mul(16, control.route, "cold route visits")?,
            4 * PROOF,
        ],
        "cold open",
    )?;
    let records = checked.transactions;
    let point_proof = mul(PROOF, records, "point proofs")?;
    let point_total = add(
        &[input.point_bytes, point_proof, checked.visits],
        "point volume",
    )?;
    let point = scale(
        point_total,
        checked.point_payload_bps,
        checked.logical,
        "point rate",
    )?;
    let foreground = add(&[checked.movement, checked.scan, point], "foreground rate")?;
    let repair_sample = add(&[stored, cold, checked.catalog], "repair sample")?;
    let return_sample = add(&[return_body, checked.catalog, cold], "return sample")?;
    let repair_phase = rate(
        repair_sample,
        checked.history,
        checked.logical,
        checked.repair_seconds,
    )?;
    let return_phase = rate(
        return_sample,
        checked.history,
        checked.logical,
        checked.audit_seconds - checked.repair_seconds,
    )?;
    let shared = add(
        &[
            foreground,
            control.audit_replay_phase,
            repair_phase.max(return_phase),
        ],
        "rescheduled shared rate",
    )?;
    let link = rate(
        input.peak_bytes,
        checked.history,
        checked.logical,
        checked.repair_seconds,
    )?;
    let floor = rate(
        geometry.floor_bytes,
        checked.history,
        checked.logical,
        checked.repair_seconds,
    )?;
    let interrupted_extra = add(
        &[input.partial_repair_bytes, cold],
        "interrupted extra work",
    )?;
    let interrupted_sample = add(&[repair_sample, interrupted_extra], "interrupted sample")?;
    let interrupted_phase = rate(
        interrupted_sample,
        checked.history,
        checked.logical,
        checked.repair_seconds,
    )?;
    let interrupted_shared = add(
        &[
            foreground,
            control.audit_replay_phase,
            interrupted_phase.max(return_phase),
        ],
        "interrupted shared rate",
    )?;
    let fits_shared = u128::from(shared) * 5 <= u128::from(checked.shared_budget) * 4;
    let fits_link = u128::from(link) * 5 <= u128::from(checked.link_budget) * 4;
    let fits_with_headroom = fits_shared && fits_link;
    let fits_quarter_link = u128::from(link) * 5 <= u128::from(checked.link_budget) && fits_shared;
    let scaled_shared = u128::from(checked.shared_budget) * u128::from(groups);
    let scaled_link = u128::from(checked.link_budget) * u128::from(groups);
    let fits_at_equal_cost =
        u128::from(shared) * 5 <= scaled_shared && u128::from(link) * 5 <= scaled_link;
    let control_fits_with_headroom = u128::from(control.shared) * 5
        <= u128::from(checked.shared_budget) * 4
        && u128::from(control.link) * 5 <= u128::from(checked.link_budget) * 4;
    let control_fits_at_equal_cost = u128::from(control.shared) * 5 <= scaled_shared
        && u128::from(control.link) * 5 <= scaled_link;
    let floor_exceeds_quarter_link = u128::from(floor) * 5 > u128::from(checked.link_budget);
    let interrupted_fits_shared =
        u128::from(interrupted_shared) * 5 <= u128::from(checked.shared_budget) * 4;
    let usable_shared = fraction(checked.shared_budget, 4, 5, "usable shared budget")?;
    let usable_link = fraction(checked.link_budget, 4, 5, "usable link budget")?;
    let quarter_link = fraction(checked.link_budget, 1, 5, "quarter link budget")?;
    let equal_shared = fraction(checked.shared_budget, groups, 4, "equal-cost shared budget")?;
    let equal_link = fraction(checked.link_budget, groups, 4, "equal-cost link budget")?;
    let folded = 2 * (groups / 4) + (groups % 4).saturating_sub(2);
    let cycle_us = add(
        &[input.repair_us, input.restart_us],
        "open plus repair time",
    )?;
    let repair_sets = sets(
        checked.history,
        checked.logical,
        checked.repair_seconds,
        input.repair_us,
    )?;
    let cycle_sets = sets(
        checked.history,
        checked.logical,
        checked.repair_seconds,
        cycle_us,
    )?;
    let restart_sets = sets(
        checked.history,
        checked.logical,
        checked.audit_seconds,
        input.restart_us,
    )?;
    let repair_vs_control = match control.slowest_repair_us {
        Some(base) if base > 0 => Some(scale(input.repair_us, 10_000, base, "repair ratio")?),
        _ => None,
    };
    let restart_vs_control = match control.restart_us {
        Some(base) if base > 0 => Some(scale(input.restart_us, 10_000, base, "restart ratio")?),
        _ => None,
    };
    let same_media_as_report = groups == 4
        && input.group_bytes == control.group_bytes
        && input.peak_bytes == control.peak
        && input.allocated_bytes == control.allocated;
    Ok(json!({
        "schema": RESULT_SCHEMA,
        "planning_only": true,
        "qualification_evidence": false,
        "deployment_effect": "none",
        "manifest_sha256": checked.manifest,
        "groups": groups,
        "required": required,
        "slots": 2 * groups,
        "shared_bps": shared,
        "link_bps": link,
        "fits_with_headroom": fits_with_headroom,
        "fits_quarter_link": fits_quarter_link,
        "control_fits_at_equal_cost": control_fits_at_equal_cost,
        "interrupted_shared_bps": interrupted_shared,
        "geometry": {
            "ranges": checked.lengths.len(),
            "logical_bytes": checked.logical,
            "history_bytes": checked.history,
            "group_bytes": input.group_bytes,
            "modelled_group_bytes": geometry.group_bytes,
            "group_bytes_matches_geometry": input.group_bytes == geometry.group_bytes,
            "largest_piece_bytes": geometry.largest_piece,
            "floor_link_bytes": geometry.floor_bytes,
            "floor_link_bps": floor,
            "peak_bytes": input.peak_bytes,
            "stored_bytes": stored,
            "return_body_bytes": return_body,
        },
        "point": {
            "shard_bytes": input.point_bytes,
            "reads": input.point_reads,
            "proof_records": records,
            "proof_bytes": point_proof,
            "visit_bytes": checked.visits,
            "total_bytes": point_total,
            "bps": point,
            "control_bps": control.point_bps,
            "reproduces_control": groups == 4 && point == control.point_bps,
            "reads_divisible_by_required": input.point_reads.is_multiple_of(required),
        },
        "budget": checked.budget,
        "control": {
            "source": "bench-extent-rescheduled",
            "shared_bps": control.shared,
            "link_bps": control.link,
            "floor_link_bps": control.floor,
            "repair_phase_bps": control.repair_phase,
            "return_phase_bps": control.return_phase,
            "audit_replay_phase_bps": control.audit_replay_phase,
            "stored_bytes": control.stored,
            "group_bytes": control.group_bytes,
            "peak_link_bytes": control.peak,
            "cold_open_bytes": control.cold,
            "catalog_bytes_per_sweep": control.catalog,
            "route_bytes": control.route,
            "allocated_bytes": control.allocated,
            "point_bps": control.point_bps,
            "repair_sample_bytes": control.repair_sample,
            "return_sample_bytes": control.return_sample,
            "slowest_repair_us": control.slowest_repair_us,
            "restart_us": control.restart_us,
            "timer_us_per_repeated_sample": control.timer_us,
            "timer_only_sets": control.timer_sets,
        },
        "repair": {
            "sample_bytes": repair_sample,
            "phase_bps": repair_phase,
            "return_sample_bytes": return_sample,
            "return_phase_bps": return_phase,
            "foreground_bps": foreground,
            "movement_bps": checked.movement,
            "scan_bps": checked.scan,
            "audit_replay_phase_bps": control.audit_replay_phase,
            "record_bytes": input.repair_record_bytes,
            "cold_open_bytes": cold,
            "cold_record_bytes": input.cold_record_bytes,
            "seal_bytes":input.seal_bytes,
            "cold_read_bytes": input.cold_read_bytes,
            "cold_vs_control_bps": scale(cold, 10_000, control.cold, "cold ratio")?,
        },
        "screens": {
            "usable_shared_bps": usable_shared,
            "usable_link_bps": usable_link,
            "quarter_link_bps": quarter_link,
            "shared_margin_bps": usable_shared.saturating_sub(shared),
            "shared_shortfall_bps": shared.saturating_sub(usable_shared),
            "link_margin_bps": usable_link.saturating_sub(link),
            "link_shortfall_bps": link.saturating_sub(usable_link),
            "quarter_link_margin_bps": quarter_link.saturating_sub(link),
            "control_shared_shortfall_bps": control.shared.saturating_sub(usable_shared),
            "fits_at_equal_cost": fits_at_equal_cost,
            "control_fits_with_headroom": control_fits_with_headroom,
            "floor_exceeds_quarter_link": floor_exceeds_quarter_link,
            "equal_cost": {
                "numerator": groups,
                "denominator": 4,
                "shared_bps": equal_shared,
                "link_bps": equal_link,
            },
            "independence_collapse": {
                "survivors_if_folded_onto_four_sites": folded,
                "required_pieces": required,
                "decodable_if_folded": folded >= required,
                "missing_pieces": required.saturating_sub(folded),
            },
        },
        "interrupted": {
            "shared_bps": interrupted_shared,
            "phase_bps": interrupted_phase,
            "sample_bytes": interrupted_sample,
            "partial_repair_bytes": input.partial_repair_bytes,
            "open_bytes": cold,
            "extra_bytes": interrupted_extra,
            "fits_shared_with_headroom": interrupted_fits_shared,
        },
        "media": {
            "allocated_bytes": input.allocated_bytes,
            "map_bytes": input.map_bytes,
            "map_bytes_per_group": input.map_bytes.div_ceil(groups),
            "allocated_vs_control_bps": scale(input.allocated_bytes, 10_000, control.allocated, "footprint ratio")?,
            "allocated_per_stored_bps": scale(input.allocated_bytes, 10_000, stored, "footprint per stored byte")?,
            "map_vs_allocated_bps": scale(input.map_bytes, 10_000, input.allocated_bytes, "map ratio")?,
            "stored_vs_control_bps": scale(stored, 10_000, control.stored, "stored ratio")?,
            "same_media_as_report": same_media_as_report,
        },
        "workers": {
            "utilization_percent": UTILIZATION,
            "repair_us": input.repair_us,
            "restart_us": input.restart_us,
            "open_plus_repair_us": cycle_us,
            "repair_sets_at_80": repair_sets,
            "open_plus_repair_sets_at_80": cycle_sets,
            "restart_sets_per_audit_at_80": restart_sets,
            "single_set_meets_repair_cadence": repair_sets <= 1,
            "open_plus_repair_single_set_meets_cadence": cycle_sets <= 1,
            "control_slowest_repair_us": control.slowest_repair_us,
            "control_restart_us": control.restart_us,
            "repair_vs_control_bps": repair_vs_control,
            "restart_vs_control_bps": restart_vs_control,
        },
        "assumptions": ASSUMPTIONS,
    }))
}
