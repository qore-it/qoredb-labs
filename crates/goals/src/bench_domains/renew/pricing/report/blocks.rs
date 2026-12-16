//! One JSON block per measured or derived charge.
use super::super::Input;
use super::super::arithmetic::{
    Res, add, capacity, difference, fits, fraction, mul, scale, sets, sub,
};
use super::super::arm::{Arm, PROOF};
use super::super::plans::{PAGE, Plan, Prices};
use super::UTILIZATION;
use super::screens::Screens;
use serde_json::{Map, Value, json};

fn plan_json(plan: &Plan, arm: &Arm, screens: &Screens) -> Value {
    json!({
        "sample_bytes": plan.sample,
        "phase_bps": plan.phase,
        "shared_bps": plan.shared,
        "link_bytes": plan.link_bytes,
        "link_bps": plan.link,
        "fits_with_headroom": screens.fits_at_1x(plan),
        "fits_at_150_percent": screens.fits_at_150(plan),
        "fits_at_equal_cost": screens.fits_at_equal_cost(plan, arm.groups),
        "fits_slow_link": screens.fits_slow_link(plan),
    })
}

pub(super) fn plans(arm: &Arm, prices: &Prices, screens: &Screens) -> Value {
    json!({
        "normal": plan_json(&prices.normal, arm, screens),
        "verified_restart": plan_json(&prices.verified, arm, screens),
        "terminal_recheck":plan_json(&prices.terminal,arm,screens),
        "full_restart": plan_json(&prices.full, arm, screens),
        "ordinary_targeted": plan_json(&prices.ordinary, arm, screens),
        "normal_fits_with_headroom": screens.fits_at_1x(&prices.normal),
    })
}

pub(super) fn charges(arm: &Arm, input: &Input, prices: &Prices) -> Value {
    json!({
        "bind_bytes": prices.charges.bind,
        "record_walk_removed_bytes": arm.repair.cold_record,
        "root_bytes": input.root_bytes,
        "cold_route_bytes": input.cold_route_bytes,
        "body_bytes": prices.charges.body,
        "route_bytes": input.route_bytes,
        "witness_bytes": input.witness_bytes,
        "directory_bytes": prices.charges.directory,
        "sweep_overhead_bytes":prices.charges.repeated_header,
        "installation_bytes":prices.charges.installation,
        "complete_renewal_bytes": prices.normal.sample,
        "control_body_bytes": prices.charges.control_body,
        "control_bind_bytes": prices.charges.control_bind,
        "point_route_bytes": input.point_route_bytes,
    })
}

pub(super) fn point(arm: &Arm, input: &Input, prices: &Prices) -> Value {
    json!({
        "shard_bytes": arm.point.shard,
        "proof_bytes": arm.point.proof,
        "visit_bytes": arm.point.visit,
        "route_bytes": input.point_route_bytes,
        "total_bytes": prices.point_total,
        "bps": prices.point_bps,
        "arm_bps": arm.point.bps,
        "reproduces_arm_pass": prices.point_bps == arm.point.bps,
        "records": arm.point.records,
        "reads": arm.point.reads,
        "foreground_bps": prices.foreground,
    })
}

pub(super) fn interrupt(arm: &Arm, input: &Input, prices: &Prices) -> Res<Value> {
    Ok(json!({
        "extra_bind_bytes": prices.charges.bind,
        "first_target_bytes": input.first_target_bytes,
        "first_route_bytes": input.first_route_bytes,
        "first_witness_bytes": input.first_witness_bytes,
        "total_repeat_bytes": sub(
            prices.verified.sample,
            prices.normal.sample,
            "verified repeat work",
        )?,
        "header_marker_visits_inside_bind_bytes": add(
            &[
                mul(16, arm.control.route, "marker visits")?,
                mul(4, PROOF, "boundary proofs")?,
            ],
            "header and marker visits",
        )?,
        "donors_reread": false,
    }))
}

pub(super) fn full_restart(input: &Input, prices: &Prices) -> Res<Value> {
    Ok(json!({
        "extra_bind_bytes": prices.charges.bind,
        "extra_route_bytes": input.first_route_bytes,
        "link_extra_bytes": input.first_peak_bytes,
        "repeat_bytes_over_complete": sub(
            prices.full.sample,
            prices.normal.sample,
            "full restart repeat work",
        )?,
        "repeat_bytes_over_verified": difference(
            prices.full.sample,
            prices.verified.sample,
            "full restart over verified",
        )?,
    }))
}

pub(super) fn ordinary(arm: &Arm, input: &Input, prices: &Prices) -> Res<Value> {
    Ok(json!({
        "media": "ordinary four-group control media",
        "sample_bytes": prices.ordinary.sample,
        "repeat_bytes_over_control": sub(
            prices.ordinary.sample,
            arm.control.sample,
            "ordinary repeat work",
        )?,
        "target_plus_helper_bytes": mul(2, input.control_target_bytes, "target and helper")?,
        "second_open_bytes":arm.control.cold,
        "peak_link_bytes":input.control_peak,
        "record_walk_bytes": input.first_record_bytes,
        "uses_control_bind": true,
    }))
}

pub(super) fn validation(arm: &Arm, input: &Input, prices: &Prices) -> Value {
    json!({
        "target_prefix_verified": true,
        "target_prefix_bytes": input.first_target_bytes,
        "target_prefix_rehashed_against_bound_commitments": true,
        "donor_checks_deferred": true,
        "donor_reverified_on_resume": false,
        "absent_donor_counted_as_verified": false,
        "equality_claim": "every target prefix byte is re-hashed against the bound commitments; donor bytes are not read again, so their checks stay deferred and gain no credit",
        "independent_audit_bps": arm.repair.audit_replay,
        "handback_return_bps": prices.charges.return_phase,
        "first_record_bytes": input.first_record_bytes,
    })
}

pub(super) fn retained(arm: &Arm, input: &Input, prices: &Prices) -> Res<Value> {
    let growth = super::super::arithmetic::field(arm.budget.get("growth_payload_bps"), "growth")?;
    let install = scale(
        prices.charges.installation,
        growth,
        arm.logical,
        "enrollment at growth",
    )?;
    let together = add(
        &[install, prices.verified.shared],
        "restart while enrolling",
    )?;
    Ok(json!({
        "root_bytes": input.root_bytes,
        "route_bytes": input.route_bytes,
        "witness_bytes": input.witness_bytes,
        "directory_bytes": prices.charges.directory,
        "directory_per_range_bytes": prices.charges.directory.div_ceil(arm.ranges),
        "directory_vs_coded_bps": scale(
            prices.charges.directory,
            10_000,
            arm.stored,
            "directory share",
        )?,
        "directory_vs_logical_bps": scale(
            prices.charges.directory,
            10_000,
            arm.logical,
            "directory logical share",
        )?,
        "catalog_added_bytes": input.catalog_added_bytes,
        "catalog_added_vs_coded_bps": scale(
            input.catalog_added_bytes,
            10_000,
            arm.stored,
            "catalog growth share",
        )?,
        "table_keys_bytes":input.table_keys_bytes,
        "total_bytes":prices.charges.retained,
        "enrollment_media_bytes":input.install_read_bytes,
        "enrollment_open_bytes":arm.repair.cold_open,
        "enrollment_catalog_bytes":arm.control.catalog,
        "enrollment_at_growth_bps":install,
        "concurrent_shared_bps":together,
        "concurrent_fits":fits(together,arm.shared_budget,1,1) && fits(prices.verified.link,arm.link_budget,1,1),
        "concurrent_fits_at_150_percent":fits(together,arm.shared_budget,3,2) && fits(prices.verified.link,arm.link_budget,3,2),
    }))
}

pub(super) fn cold_page(prices: &Prices, screens: &Screens) -> Res<Value> {
    let page = &prices.verified_page;
    Ok(json!({
        "page_bytes": PAGE,
        "bind_bytes": prices.charges.bind,
        "bind_pages": page.pages,
        "bind_at_page_floor_bytes": page.bind,
        "padding_bytes": sub(page.bind, prices.charges.bind, "page padding")?,
        "normal_shared_bps": prices.normal_page.plan.shared,
        "verified_restart_shared_bps": page.plan.shared,
        "extra_bps": sub(page.plan.shared, prices.verified.shared, "page extra rate")?,
        "fits_with_headroom": screens.fits_at_1x(&page.plan),
    }))
}

pub(super) fn screens(arm: &Arm, input: &Input, prices: &Prices, screens: &Screens) -> Res<Value> {
    let verified = &prices.verified;
    let detached = add(
        &[prices.foreground, arm.repair.audit_replay],
        "detached shared charges",
    )?;
    let phase_150 = screens.usable_150_shared.saturating_sub(detached);
    let capacity_150 = capacity(phase_150, arm.history, arm.logical, arm.repair_seconds)?;
    let mut equal = Map::new();
    equal.insert("numerator".into(), json!(arm.groups));
    equal.insert("denominator".into(), json!(4));
    equal.insert("shared_bps".into(), json!(screens.equal_shared));
    equal.insert("link_bps".into(), json!(screens.equal_link));
    equal.insert(
        "fits".into(),
        json!(screens.fits_at_equal_cost(verified, arm.groups)),
    );
    let mut provision = Map::new();
    provision.insert("numerator".into(), json!(3));
    provision.insert("denominator".into(), json!(2));
    provision.insert(
        "shared_bps".into(),
        json!(fraction(arm.shared_budget, 3, 2, "1.5x shared budget")?),
    );
    provision.insert(
        "link_bps".into(),
        json!(fraction(arm.link_budget, 3, 2, "1.5x link budget")?),
    );
    provision.insert("usable_shared_bps".into(), json!(screens.usable_150_shared));
    provision.insert("phase_budget_bps".into(), json!(phase_150));
    provision.insert("usable_link_bps".into(), json!(screens.usable_150_link));
    provision.insert(
        "extra_shared_capacity_bytes".into(),
        json!(sub(
            capacity_150,
            prices.shared_capacity,
            "1.5x extra shared capacity"
        )?),
    );
    provision.insert("fits".into(), json!(screens.fits_at_150(verified)));
    let shared = prices.shared_capacity.saturating_sub(verified.sample);
    let link = prices.link_capacity.saturating_sub(verified.link_bytes);
    let quarter = prices
        .quarter_link_capacity
        .saturating_sub(verified.link_bytes);
    Ok(json!({
        "usable_shared_bps": screens.usable_shared,
        "usable_link_bps": screens.usable_link,
        "quarter_link_bps": screens.quarter_link,
        "shared_phase_budget_bps": prices.shared_phase_bps,
        "shared_phase_budget_150_bps": phase_150,
        "shared_capacity_bytes": prices.shared_capacity,
        "link_capacity_bytes": prices.link_capacity,
        "quarter_link_capacity_bytes": prices.quarter_link_capacity,
        "verified_shared_margin_bytes": shared,
        "verified_shared_shortfall_bytes": verified.sample.saturating_sub(prices.shared_capacity),
        "verified_link_margin_bytes": link,
        "verified_link_shortfall_bytes": verified.link_bytes.saturating_sub(prices.link_capacity),
        "verified_quarter_link_margin_bytes": quarter,
        "first_target_fits_shared_margin":input.first_target_bytes<=prices.shared_capacity
            .saturating_sub(verified.sample-input.first_target_bytes),
        "shared_margin_bps": screens.usable_shared.saturating_sub(verified.shared),
        "shared_shortfall_bps": verified.shared.saturating_sub(screens.usable_shared),
        "link_margin_bps": screens.usable_link.saturating_sub(verified.link),
        "link_shortfall_bps": verified.link.saturating_sub(screens.usable_link),
        "quarter_link_margin_bps": screens.quarter_link.saturating_sub(verified.link),
        "base_renewal_shared_fits": screens.fits_at_1x(&prices.normal),
        "base_renewal_link_fits": fits(prices.normal.link, screens.link, 1, 1),
        "equal_cost": Value::Object(equal),
        "provision_150": Value::Object(provision),
    }))
}

pub(super) fn domain(arm: &Arm) -> Value {
    let folded = 2 * (arm.groups / 4) + (arm.groups % 4).saturating_sub(2);
    json!({
        "survivors_if_folded_onto_four_sites": folded,
        "required_pieces": arm.required,
        "decodable_if_folded": folded >= arm.required,
        "missing_pieces": arm.required.saturating_sub(folded),
    })
}

pub(super) fn workers(arm: &Arm, input: &Input) -> Res<Value> {
    let two_call_us = add(
        &[
            mul(2, input.restart_us, "two restart opens")?,
            input.repair_us,
        ],
        "two-call service time",
    )?;
    let full_call_us = add(&[input.restart_us, input.full_us], "full-call service time")?;
    let verified_sets = sets(arm.history, arm.logical, arm.repair_seconds, two_call_us)?;
    let full_sets = sets(arm.history, arm.logical, arm.repair_seconds, full_call_us)?;
    Ok(json!({
        "utilization_percent": UTILIZATION,
        "repair_us": input.repair_us,
        "restart_us": input.restart_us,
        "two_call_us": two_call_us,
        "full_call_us": full_call_us,
        "repair_sets_at_80": sets(
            arm.history,
            arm.logical,
            arm.repair_seconds,
            input.repair_us,
        )?,
        "restart_sets_per_audit_at_80": sets(
            arm.history,
            arm.logical,
            arm.audit_seconds,
            input.restart_us,
        )?,
        "verified_sets_at_80": verified_sets,
        "uninterrupted_sets_at_80": full_sets,
        "verified_single_set_meets_repair_cadence": verified_sets <= 1,
        "uninterrupted_single_set_meets_repair_cadence": full_sets <= 1,
        "control_slowest_repair_us": arm.control.slowest_repair_us,
        "control_restart_us": arm.control.restart_us,
    }))
}

pub(super) fn control(arm: &Arm, screens: &Screens) -> Value {
    let price = &arm.control;
    json!({
        "source": "bench-extent-rescheduled",
        "shared_bps": price.shared,
        "link_bps": price.link,
        "fits_with_headroom": fits(price.shared, screens.shared, 1, 1)
            && fits(price.link, screens.link, 1, 1),
        "fits_at_equal_cost": fits(price.shared, screens.shared, arm.groups, 4)
            && fits(price.link, screens.link, arm.groups, 4),
        "fits_slow_link": fits(price.link, screens.link, 1, 4),
        "cold_open_bytes": price.cold,
        "catalog_bytes_per_sweep": price.catalog,
        "route_bytes": price.route,
        "peak_link_bytes": price.peak,
        "coded_bytes": price.stored,
        "group_bytes": price.group_bytes,
        "repair_sample_bytes": price.sample,
        "return_sample_bytes": price.return_sample,
        "repair_phase_bps": price.phase,
        "return_phase_bps": price.return_phase,
        "audit_replay_phase_bps": price.audit_replay,
    })
}

pub(super) fn evidence(arm: &Arm) -> Value {
    json!({
        "arm": {
            "ranges": arm.ranges,
            "logical_bytes": arm.logical,
            "history_bytes": arm.history,
            "repair_seconds": arm.repair_seconds,
            "audit_seconds": arm.audit_seconds,
            "coded_bytes": arm.stored,
            "group_bytes": arm.group_bytes,
            "peak_link_bytes": arm.peak,
            "largest_piece_bytes": arm.largest_piece,
            "record_walk_bytes": arm.repair.cold_record,
            "arm_cold_open_bytes": arm.repair.cold_open,
            "arm_repair_sample_bytes": arm.repair.sample,
            "arm_foreground_bps": arm.repair.foreground,
            "movement_bps": arm.movement,
            "scan_bps": arm.scan,
        },
        "restart": {
            "repeat_bytes": arm.restart.extra_bytes,
            "first_call_us": arm.restart.first_us,
            "first_call_missing": arm.restart.first_missing,
            "complete_first_page": arm.restart.complete_first_page,
            "from_zero_us": arm.restart.from_zero_us,
            "resumed_us": arm.restart.resumed_us,
        },
        "recorded": {
            "shared_bps": arm.recorded.shared,
            "link_bps": arm.recorded.link,
            "interrupted_shared_bps": arm.recorded.interrupted_shared,
            "bundle_reproduced": true,
        },
    })
}
