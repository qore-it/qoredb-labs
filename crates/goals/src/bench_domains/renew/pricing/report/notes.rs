//! Declared assumptions, formulas, omissions and the computed counterexamples.
use super::super::Input;
use super::super::arithmetic::{Res, fits, sub};
use super::super::arm::Arm;
use super::super::plans::Prices;
use super::screens::Screens;

pub(super) const ASSUMPTIONS: [&str; 16] = [
    "route_bytes, first_route_bytes and every sparse route charge are measured inputs that already include the 36 + 32*ceil(log2(extents)) inclusion path per extent record over the 96 + 5*count base; this price neither re-derives nor caps them",
    "root_bytes includes the 173-byte root value",
    "the cold bind replaces the full record walk of the arm's open with one root record plus one open's boundary lookups, and keeps the control's marker and boundary-proof visits",
    "a complete renewal reads all routes, but no witnesses; a continuation additionally reads the prefix routes and witnesses",
    "the verified restart resumes at the extent boundary, repairs the suffix and re-hashes the target prefix only; no donor is read again",
    "from zero repeats the bind, first route and measured prefix recheck with k donors; an extra catalog turn pays 57 bytes and two marker visits",
    "the ordinary targeted alternative uses two ordinary opens, the original four-group pieces, one prefix helper and an extra prefix catalog pass",
    "the control price is the checked bench-extent rescheduled rate, never a prototype replay and never a device claim",
    "independent audit stays separate; handback uses the bounded open and route walk, with the ordinary control retaining its own return schedule",
    "growth and scan payload rates are the arm's assessed four-group values; the prototype measured neither",
    "sparse point traffic is the measured pass plus routing; no cache, directory memo or prefix credit is granted",
    "worker sets use the checked capacity floor at 80%; the restart floor uses the audit window",
    "equal equipment cost scales both budgets by groups/4 at unchanged unit prices",
    "the 1.5x provision sensitivity is a price sensitivity, not a purchasable capacity",
    "a quarter-rate busiest helper limits one directed link to 25% of provision before the same 20% reserve",
    "no qualification, deployment or cross-site topology effect follows from this sensitivity",
];

pub(super) const OMISSIONS: [&str; 10] = [
    "no CPU, allocator, page-cache residency, staging space or rename cost is priced",
    "catalog_added_bytes is reported as real store length growth and is not charged to either channel",
    "enrollment at growth is a separate sensitivity for independent new samples; no assumption that repeatedly enrolling a growing prefix is bounded",
    "no credit is granted for a cursor, a persisted health token, a filename or a prior process's counters",
    "an absent donor is never counted as verified, so the withheld group's handback stays a separate paid item",
    "the arm's measured audit replay, movement and scan rates are held, not re-measured for this design",
    "network rates, slow helpers and independent site placement are modeled, not measured on a network",
    "the four-group ordinary alternative is priced on the control's media, so its price is comparable but not additive",
    "physical page rounding is shown only as a separate cold-bind sensitivity, not inside the quoted prices",
    "the byte model uses logical record sizes, not allocator writes; table keys are included in retained metadata and enrollment",
];

pub(super) const FORMULAS: [&str; 12] = [
    "bind = repair.cold_open_bytes - repair.cold_record_bytes + root_bytes + cold_route_bytes",
    "body = repair.sample_bytes - repair.cold_open_bytes = coded bytes + control catalog",
    "complete = body + bind + route_bytes",
    "verified_restart = complete + bind + first_target_bytes + first_route_bytes + first_witness_bytes + extra sweep header if suffix nonempty",
    "full_restart = complete + bind + measured from-zero extra bytes + first route + sweep header",
    "ordinary_targeted = control.repair_sample_bytes + control.cold + 2*control_target_bytes + first_record_bytes + sweep header",
    "sparse point volume = arm shard + arm proof + arm visit + point_route_bytes",
    "phase(sample) = ceil(sample * history / (logical * repair_seconds))",
    "link(peak) = ceil(peak * history / (logical * repair_seconds)); take maxima after adding each repeated link to its own original load",
    "shared = movement + scan + sparse point + independent audit replay + max(phase, measured handback return phase)",
    "fits(bps, budget, num/den) <=> bps * 5 * den <= budget * num * 4",
    "cold 4 KiB bind = ceil(bind / 4096) * 4096, substituted for bind in both renewal plans",
];

pub(super) fn counterexamples(
    arm: &Arm,
    input: &Input,
    prices: &Prices,
    screens: &Screens,
) -> Res<Vec<String>> {
    let normal = &prices.normal;
    let verified = &prices.verified;
    let extra = sub(verified.sample, normal.sample, "verified repeat work")?;
    let margin = prices
        .shared_capacity
        .saturating_sub(verified.sample - input.first_target_bytes);
    let folded = 2 * (arm.groups / 4) + (arm.groups % 4).saturating_sub(2);
    let mut lines = vec![
        format!(
            "a verified restart still pays {extra} B of repeat work over the complete renewal ({} B); the arm measured {} B of repeated work and {} us for the interrupted first call",
            normal.sample, arm.restart.extra_bytes, arm.restart.first_us
        ),
        format!(
            "the from-zero restart differs by {:+} B from verified continuation; its extra donor, target and original record reads are {} B",
            prices.full.sample as i128 - verified.sample as i128,
            arm.restart.extra_bytes
        ),
        format!(
            "there is no prefix donor credit; the returned group needs {} B/s in its own window",
            prices.charges.return_phase
        ),
    ];
    if !fits(normal.link, screens.link, 1, 1) {
        lines.push(format!(
            "the complete renewal already needs {} B/s on the busiest direct link against {} B/s usable, so no bound on restart repeat work admits this arm",
            normal.link, screens.usable_link
        ));
    }
    if !screens.fits_slow_link(verified) {
        lines.push(format!(
            "at a quarter-rate helper the busiest direct link needs {} B/s against {} B/s usable",
            verified.link, screens.quarter_link
        ));
    }
    if input.first_target_bytes > margin {
        lines.push(format!(
            "one first-unit target of {} B exceeds the {margin} B left after other modeled charges",
            input.first_target_bytes
        ));
    }
    if folded < arm.required {
        lines.push(format!(
            "folding {} nominal groups onto four sites leaves {folded} of {} required pieces, so the same two site losses stay undecodable",
            arm.groups, arm.required
        ));
    }
    if prices.verified_page.bind > prices.charges.bind {
        lines.push(format!(
            "full 4 KiB page rounding for the bind adds {} B per call, raising the verified price from {} to {} B/s",
            prices.verified_page.bind - prices.charges.bind,
            verified.shared,
            prices.verified_page.plan.shared
        ));
    }
    if !screens.fits_at_150(verified) {
        lines.push(format!(
            "1.5x provision still leaves the verified restart short: {} / {} B/s against {} / {} B/s usable",
            verified.shared,
            verified.link,
            screens.usable_150_shared,
            screens.usable_150_link
        ));
    }
    Ok(lines)
}
