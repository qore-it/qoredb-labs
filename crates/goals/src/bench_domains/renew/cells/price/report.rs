//! Aggregate lane bills into the worst case of each fault class.
use super::super::super::pricing::arithmetic::{Res, add, fraction, mul, rate, scale};
use super::case::{Bill, Class};
use super::prior::Prior;
use serde_json::{Value, json};

const SCHEMA: &str = "qoredb-goals/renew-cells-price/v1";

struct Aggregate {
    class: Class,
    cases: u64,
    fitting_1x: u64,
    fitting_150: u64,
    fitting_relay: u64,
    lost: u64,
    donor: u64,
    peak: u64,
    link: u64,
    shared: u64,
    fits_1x: bool,
    fits_150: bool,
    fits_slow_150: bool,
    relay_fits: bool,
    relay_bytes: u64,
    relay_shared: u64,
    slow_group_impossible: bool,
    nominal_over: bool,
    max_sender: u64,
    worst: usize,
}

pub(super) fn render(
    prior: &Prior,
    lanes: u64,
    devices: u64,
    allocation: u64,
    files: u64,
    bills: &[Bill],
) -> Res<Value> {
    let single = aggregate(bills, Class::Single, prior)
        .ok_or_else(|| qoredb_goals::GoalError::Invalid("missing single-group bills".into()))?;
    let group = aggregate(
        bills,
        if lanes == 1 {
            Class::Single
        } else {
            Class::Group
        },
        prior,
    )
    .ok_or_else(|| qoredb_goals::GoalError::Invalid("missing whole-group bills".into()))?;
    let pair = if lanes == 1 {
        Value::Null
    } else {
        class_json(
            &aggregate(bills, Class::Pair, prior).ok_or_else(|| {
                qoredb_goals::GoalError::Invalid("missing two-group bills".into())
            })?,
            bills,
        )
    };

    let mut group_json = class_json(&group, bills);
    if let Some(object) = group_json.as_object_mut() {
        object.insert("replacement_bytes_unchanged".into(), json!(true));
        object.insert(
            "d039_terminal_shared_bps".into(),
            json!(prior.terminal.shared),
        );
    }

    let split = split(prior)?;
    let foreground = add(
        &[prior.movement, prior.scan, prior.point, prior.enrollment],
        "foreground and enrollment",
    )?;
    Ok(json!({
        "schema": SCHEMA,
        "planning_only": true,
        "qualification": "none",
        "independence_proven": false,
        "lanes": lanes,
        "devices": devices,
        "allocated_bytes": allocation,
        "files": files,
        "group_bytes": prior.group_bytes,
        "manifest_sha256": prior.manifest,
        "budget": budget(prior)?,
        "foreground": {
            "movement_bps": prior.movement,
            "scan_bps": prior.scan,
            "point_bps": prior.point,
            "concurrent_enrollment_bps": prior.enrollment,
            "sum_bps": foreground,
            "audit_replay_bps": prior.audit_replay,
            "bounded_handback_bps": prior.handback,
        },
        "retained": {
            "route_bytes": prior.route,
            "witness_bytes": prior.witness,
            "catalog_allocation_delta": prior.allocation_delta,
            "single_spare_payload_bytes": single.lost,
            "group_spare_payload_bytes": prior.group_bytes,
            "retained_total_bytes": prior.retained_total,
            "concurrent_enrollment_bps": prior.enrollment,
        },
        "single": class_json(&single, bills),
        "pair": pair,
        "group": group_json,
        "group_replacement_unchanged": true,
        "split": split,
        "d039_terminal": d039(prior),
        "average_file_overhead": {
            "devices": devices,
            "allocation_bytes": allocation,
            "files": files,
            "files_per_device_ceil": files.div_ceil(devices),
            "allocated_bytes_per_device_ceil": allocation.div_ceil(devices),
            "allocated_bytes_per_file_ceil": allocation.div_ceil(files),
        },
        "approved_independent_prices": false,
        "approved_independent_sites": false,
        "assumptions": [
            "planning only: no independent device, channel, site or hardware is proven or approved",
            "one verified bench-renew four-group arm supplies every denominator; history is the full 2 PB retained logical payload",
            "an interruption charges the measured first sweep, one fresh H target read on restart with no donors, two cold binds, two original catalogs and two route+witness walks",
            "movement, scan and point rates are kept, concurrent enrollment is charged, and the bound is the larger of the repair phase and the existing control handback",
            "lost is the written group bytes; a 4/2 bill reads two donors per written byte and reads the written group back once",
            "the separate split is one-time 4H read, 4H write, 4H readback and one route+witness walk; it is reported separately and is not amortised into the fault shared rate",
            "the D040 relay diverts one impaired edge, not a whole slow group; charge each extra hop and reject any over-nominal other link",
            "screens use the 20% reserve at 1x and 1.5x; the quarter link at 1.5x is 0.3 of original provision",
            "each class reports the maximum of every byte and rate, every screen must hold on every supplied case, and the worst block names the highest shared case",
            "whole-group loss still replaces H; both indexed opens include the 37 B cell seal extension, with partial unsuccessful reads charged once"
        ],
    }))
}

fn aggregate(bills: &[Bill], class: Class, prior: &Prior) -> Option<Aggregate> {
    let indices: Vec<usize> = bills
        .iter()
        .enumerate()
        .filter(|(_, bill)| bill.class == class)
        .map(|(index, _)| index)
        .collect();
    let first = *indices.first()?;
    let worst = &bills[first];
    let mut aggregate = Aggregate {
        class,
        cases: u64::try_from(indices.len()).ok()?,
        fitting_1x: u64::from(fits_1x(worst, prior)),
        fitting_150: u64::from(fits_150(worst, prior)),
        fitting_relay: u64::from(worst.relay.fits),
        lost: worst.written,
        donor: worst.donor,
        peak: worst.case.peak,
        link: worst.link,
        shared: worst.shared,
        fits_1x: fits_1x(worst, prior),
        fits_150: fits_150(worst, prior),
        fits_slow_150: fits_150(worst, prior) && fits_slow_150(worst.link, prior),
        slow_group_impossible: worst.relay.group_overloaded,
        nominal_over: worst.relay.other_over,
        max_sender: worst.relay.group,
        relay_fits: worst.relay.fits,
        relay_bytes: worst.relay.bytes,
        relay_shared: worst.relay_shared,
        worst: first,
    };
    let mut best_key = key(worst);
    for &index in &indices[1..] {
        let bill = &bills[index];
        aggregate.lost = aggregate.lost.max(bill.written);
        aggregate.donor = aggregate.donor.max(bill.donor);
        aggregate.peak = aggregate.peak.max(bill.case.peak);
        aggregate.link = aggregate.link.max(bill.link);
        aggregate.shared = aggregate.shared.max(bill.shared);
        aggregate.fits_1x &= fits_1x(bill, prior);
        aggregate.fits_150 &= fits_150(bill, prior);
        aggregate.fits_slow_150 &= fits_150(bill, prior) && fits_slow_150(bill.link, prior);
        aggregate.slow_group_impossible |= bill.relay.group_overloaded;
        aggregate.nominal_over |= bill.relay.other_over;
        aggregate.max_sender = aggregate.max_sender.max(bill.relay.group);
        aggregate.relay_fits &= bill.relay.fits;
        aggregate.fitting_1x += u64::from(fits_1x(bill, prior));
        aggregate.fitting_150 += u64::from(fits_150(bill, prior));
        aggregate.fitting_relay += u64::from(bill.relay.fits);
        aggregate.relay_bytes = aggregate.relay_bytes.max(bill.relay.bytes);
        aggregate.relay_shared = aggregate.relay_shared.max(bill.relay_shared);
        let this_key = key(bill);
        if this_key > best_key {
            best_key = this_key;
            aggregate.worst = index;
        }
    }
    Some(aggregate)
}

fn key(bill: &Bill) -> (u64, u64, u64, u64, u64) {
    (
        bill.shared,
        bill.relay_shared,
        bill.case.peak,
        bill.case.target,
        bill.case.mask,
    )
}

fn class_json(aggregate: &Aggregate, bills: &[Bill]) -> Value {
    let worst = &bills[aggregate.worst];
    debug_assert_eq!(worst.class, aggregate.class);
    json!({
        "cases": aggregate.cases,
        "lost_bytes": aggregate.lost,
        "donor_bytes": aggregate.donor,
        "peak_bytes": aggregate.peak,
        "link_bps": aggregate.link,
        "shared_bps": aggregate.shared,
        "fits_1x": aggregate.fits_1x,
        "fits_150": aggregate.fits_150,
        "fits_slow_150": aggregate.fits_slow_150,
        "relay_fits_150": aggregate.relay_fits,
        "relay_bytes": aggregate.relay_bytes,
        "relay_shared_bps": aggregate.relay_shared,
        "slow_group_impossible":aggregate.slow_group_impossible,
        "over_nominal":aggregate.nominal_over,
        "max_sender_bytes":aggregate.max_sender,
        "fitting_1x_cases": aggregate.fitting_1x,
        "fitting_150_cases": aggregate.fitting_150,
        "fitting_relay_150_cases": aggregate.fitting_relay,
        "worst": {
            "target": worst.case.target,
            "held": worst.case.held,
            "mask": worst.case.mask,
            "target_read_bytes": worst.target_read,
            "written_bytes": worst.written,
            "donor_bytes": worst.donor,
            "readback_bytes": worst.readback,
            "sample_bytes": worst.sample,
            "record_bytes": worst.case.record,
            "checked_files": worst.case.files,
            "checked_parts": worst.case.parts,
            "missing_parts": worst.case.missing,
            "donor_reads": worst.case.donor_reads,
            "partial_open_bytes":worst.case.partial_open,
        },
    })
}

fn fits(bps: u64, budget: u64, numerator: u64, denominator: u64) -> bool {
    u128::from(bps) * 5 * u128::from(denominator) <= u128::from(budget) * u128::from(numerator) * 4
}

fn fits_1x(bill: &Bill, prior: &Prior) -> bool {
    fits(bill.shared, prior.shared_budget, 1, 1) && fits(bill.link, prior.link_budget, 1, 1)
}

fn fits_150(bill: &Bill, prior: &Prior) -> bool {
    fits(bill.shared, prior.shared_budget, 3, 2) && fits(bill.link, prior.link_budget, 3, 2)
}

fn fits_slow_150(link: u64, prior: &Prior) -> bool {
    u128::from(link) * 10 <= u128::from(prior.link_budget) * 3
}

fn split(prior: &Prior) -> Res<Value> {
    let h = prior.group_bytes;
    let read = mul(4, h, "split read")?;
    let write = mul(4, h, "split write")?;
    let readback = mul(4, h, "split readback")?;
    let walk = add(&[prior.route, prior.witness], "split directory walk")?;
    let sample = add(&[read, write, readback, walk], "split sample")?;
    Ok(json!({
        "read_bytes": read,
        "write_bytes": write,
        "readback_bytes": readback,
        "walk_bytes": walk,
        "sample_bytes": sample,
        "one_time_bps": rate(
            sample,
            prior.history,
            prior.logical,
            prior.repair_seconds,
        )?,
        "at_growth_bps": scale(sample, prior.growth, prior.logical, "split at growth")?,
        "separate_from_shared": true,
    }))
}

fn budget(prior: &Prior) -> Res<Value> {
    Ok(json!({
        "history_bytes": prior.history,
        "repair_seconds": prior.repair_seconds,
        "audit_seconds": prior.audit_seconds,
        "shared_bps": prior.shared_budget,
        "link_bps": prior.link_budget,
        "usable_shared_1x_bps": fraction(prior.shared_budget, 4, 5, "usable shared 1x")?,
        "usable_link_1x_bps": fraction(prior.link_budget, 4, 5, "usable link 1x")?,
        "usable_shared_150_bps": fraction(
            fraction(prior.shared_budget, 3, 2, "1.5x shared")?,
            4,
            5,
            "usable shared 1.5x",
        )?,
        "usable_link_150_bps": fraction(
            fraction(prior.link_budget, 3, 2, "1.5x link")?,
            4,
            5,
            "usable link 1.5x",
        )?,
        "quarter_link_150_bps": fraction(prior.link_budget, 3, 10, "quarter link 1.5x")?,
        "relay_fast_bps": fraction(prior.link_budget, 6, 5, "relay nominal")?,
        "relay_slow_bps": fraction(prior.link_budget, 3, 10, "relay quarter")?,
        "relay_shared_bps": fraction(prior.shared_budget, 6, 5, "relay shared")?,
    }))
}

fn d039(prior: &Prior) -> Value {
    let t = &prior.terminal;
    json!({
        "source": "prior.pricing.plans.terminal_recheck",
        "shared_bps": t.shared,
        "link_bps": t.link,
        "phase_bps": t.phase,
        "sample_bytes": t.sample,
        "link_bytes": t.link_bytes,
        "fits_with_headroom": t.fits_1x,
        "fits_at_150_percent": t.fits_150,
        "fits_slow_link": t.fits_slow_link,
        "fits_at_equal_cost": t.fits_equal_cost,
    })
}
