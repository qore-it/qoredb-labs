//! Planning only: separate repeated binds from per-sample history work.

use super::*;
use crate::bench_domains::renew::pricing::arithmetic::{add, mul, rate, scale, sub};

/// Samples one recovery binding may cover in the planning sweep.
const SAMPLES: [u64; 4] = [1, 2, 8, 32];
/// Classes the packed price aggregates: single device, ordered pair, whole group.
const CLASSES: [&str; 3] = ["single", "pair", "group"];
/// The product-matrix MBR construction is (n, k, d) = (4, 2, 2).
const MBR_STORAGE_NUM: u64 = 16;
const MBR_STORAGE_DEN: u64 = 3;
const MBR_HELPER_NUM: u64 = 2;
const MBR_HELPER_DEN: u64 = 3;

struct Basis {
    history: u64,
    logical: u64,
    repair: u64,
    handback: u64,
    shared_cap: u64,
    link_cap: u64,
    detached: u64,
    point: u64,
    group: u64,
    growth: u64,
    bind: u64,
    fixed_walk: u64,
    survey: u64,
    quiet: u64,
    handback_bytes: u64,
    conversion: u64,
}

impl Basis {
    fn load(v: &Value, prior: &Value) -> Result<Self> {
        let p = &v["pricing"];
        let b = &p["budget"];
        let f = &p["foreground"];
        let c = &p["container"];
        let history = number(b, "history_bytes")?;
        let repair = number(b, "repair_seconds")?;
        let audit = number(b, "audit_seconds")?;
        let handback = audit
            .checked_sub(repair)
            .ok_or_else(|| invalid("audit window does not exceed repair"))?;
        let logical = number(&prior["pricing"]["evidence"]["arm"], "logical_bytes")?;
        let group = number(p, "group_bytes")?;
        let growth = number(&prior["pricing"]["budget"], "growth_payload_bps")?;
        let shared_cap = number(b, "usable_shared_150_bps")?;
        let link_cap = number(b, "quarter_link_150_bps")?;
        let detached = add(
            &[number(f, "sum_bps")?, number(f, "audit_replay_bps")?],
            "detached shared work",
        )?;
        let point = number(f, "point_bps")?;
        let bind = number(c, "bind_bytes")?;
        let catalog = number(&prior["pricing"]["control"], "catalog_bytes_per_sweep")?;
        let walk = add(
            &[
                number(&p["retained"], "route_bytes")?,
                number(&p["retained"], "witness_bytes")?,
            ],
            "route and witness walk",
        )?;
        let fixed_walk = mul(2, add(&[catalog, walk], "catalog and walk")?, "two walks")?;
        let survey = number(c, "survey_bytes")?;
        let quiet = number(c, "quiet_bytes")?;
        let handback_bytes = number(c, "handback_bytes")?;
        let conversion = number(c, "split_at_growth_bps")?;
        ensure(
            history > 0
                && logical > 0
                && repair > 0
                && handback > 0
                && group > 0
                && growth > 0
                && shared_cap > 0
                && link_cap > 0
                && bind > 0
                && fixed_walk > 0
                && handback_bytes > 0,
            "scale sensitivity lacks a positive denominator or charge",
        )?;
        ensure(
            point <= detached,
            "point work exceeds the detached shared work",
        )?;
        Ok(Self {
            history,
            logical,
            repair,
            handback,
            shared_cap,
            link_cap,
            detached,
            point,
            group,
            growth,
            bind,
            fixed_walk,
            survey,
            quiet,
            handback_bytes,
            conversion,
        })
    }

    fn rate(&self, bytes: u64, seconds: u64) -> Result<u64> {
        rate(bytes, self.history, self.logical, seconds)
    }

    /// The two windows, their maximum and the unchanged priority/return split.
    fn windows(&self, volume: u64) -> Result<(u64, u64, u64)> {
        let replacing = self.rate(add(&[volume, self.survey], "surveyed sample")?, self.repair)?;
        let returning = self.rate(
            add(&[self.handback_bytes, self.quiet], "handback and quiet")?,
            self.handback,
        )?;
        Ok((replacing, returning, replacing.max(returning)))
    }

    fn detached_without_points(&self) -> Result<u64> {
        sub(self.detached, self.point, "point relief")
    }
}

struct Class {
    name: &'static str,
    sample: u64,
    donor: u64,
    written: u64,
    link: u64,
    body: u64,
}

impl Class {
    fn load(v: &Value, basis: &Basis, name: &'static str) -> Result<Option<Self>> {
        let p = &v["pricing"];
        let class = &p[name];
        if name == "pair" && number(v, "lanes")? == 1 {
            ensure(class.is_null(), "unexpected two-device price")?;
            return Ok(None);
        }
        ensure(
            p["container"][name].is_object(),
            "the priced container class is missing",
        )?;
        let sample = number(&class["worst"], "sample_bytes")?;
        let donor = number(&class["worst"], "donor_bytes")?;
        let written = number(&class["worst"], "written_bytes")?;
        let target = number(&class["worst"], "target_read_bytes")?;
        let link = number(class, "link_bps")?;
        ensure(
            number(class, "cases")? > 0,
            "a scale class needs at least one absence bill",
        )?;
        ensure(
            add(&[target, written], "target group")? == basis.group,
            "a scale class does not total one group",
        )?;
        ensure(written > 0, "a scale class needs a positive written volume")?;
        ensure(
            name != "group" || written == basis.group,
            "partial site replacement",
        )?;
        ensure(
            donor == mul(2, written, "two donors")?,
            "a 4/2 repair must read two donors per written byte",
        )?;
        let fixed = add(
            &[mul(2, basis.bind, "two binds")?, basis.fixed_walk],
            "per-sample binds and walks",
        )?;
        let body = sub(sample, fixed, "per-sample body")?;
        ensure(
            body >= add(
                &[mul(2, basis.group, "two passes")?, donor, written],
                "paid body",
            )?,
            "undercharged per-sample body",
        )?;
        ensure(link > 0, "a scale class needs a positive link price")?;
        Ok(Some(Self {
            name,
            sample,
            donor,
            written,
            link,
            body,
        }))
    }

    fn rows(&self, basis: &Basis) -> Result<Vec<Value>> {
        let two_binds = mul(2, basis.bind, "two binds")?;
        let mut out = Vec::with_capacity(SAMPLES.len());
        for samples in SAMPLES {
            let open = scale(two_binds, 1, samples, "amortised binds")?;
            let volume = add(&[self.body, open, basis.fixed_walk], "per-binding work")?;
            let (repair, returning, phase) = basis.windows(volume)?;
            let shared = add(&[basis.detached, phase], "shared with binds")?;
            let with_conversion = add(&[shared, basis.conversion], "conversion at growth")?;
            let link = self.link <= basis.link_cap;
            out.push(json!({
                "samples_per_binding":samples,
                "binds_per_binding":2,
                "open_bytes_per_sample":open,
                "repair_phase_bps":repair,
                "return_phase_bps":returning,
                "phase_bps":phase,
                "phase_is_return":returning>repair,
                "shared_bps":shared,
                "shared_gap_bps":shared.saturating_sub(basis.shared_cap),
                "with_conversion_bps":with_conversion,
                "split_gap_bps":with_conversion.saturating_sub(basis.shared_cap),
                "link_bps":self.link,
                "link_gap_bps":self.link.saturating_sub(basis.link_cap),
                "fits_priority":shared<=basis.shared_cap&&link,
                "fits_split":with_conversion<=basis.shared_cap&&link,
            }));
        }
        Ok(out)
    }

    fn free(&self, basis: &Basis, samples: u64, baseline: &Value) -> Result<Value> {
        let open = scale(
            mul(2, basis.bind, "two binds")?,
            1,
            samples,
            "amortised binds",
        )?;
        let body = sub(self.body, self.donor, "free donor relief")?;
        let volume = add(&[body, open, basis.fixed_walk], "relieved work")?;
        let (repair, returning, phase) = basis.windows(volume)?;
        let detached = basis.detached_without_points()?;
        let shared = add(&[detached, phase], "relieved shared")?;
        let with_conversion = add(&[shared, basis.conversion], "relieved conversion")?;
        let shared_fits = with_conversion <= basis.shared_cap;
        let link_fits = self.link <= basis.link_cap;
        let base = number(baseline, "with_conversion_bps")?;
        Ok(json!({
            "samples_per_binding":samples,
            "points_bps":basis.point,
            "donor_bytes":self.donor,
            "donor_bps":basis.rate(self.donor,basis.repair)?,
            "repair_phase_bps":repair,
            "return_phase_bps":returning,
            "phase_bps":phase,
            "shared_bps":shared,
            "with_conversion_bps":with_conversion,
            "split_gap_bps":with_conversion.saturating_sub(basis.shared_cap),
            "relief_vs_own_baseline_bps":sub(base,with_conversion,"free relief")?,
            "link_bps":self.link,
            "link_gap_bps":self.link.saturating_sub(basis.link_cap),
            "shared_fits":shared_fits,
            "link_fits":link_fits,
            "fits":shared_fits&&link_fits,
            "shared_only_failure":!shared_fits&&link_fits,
            "link_failure":!link_fits
        }))
    }

    fn relief(&self, basis: &Basis, rows: &[Value]) -> Result<Value> {
        let first = rows
            .first()
            .ok_or_else(|| invalid("missing grouping row"))?;
        let last = rows.last().ok_or_else(|| invalid("missing grouping row"))?;
        let shared = *SAMPLES.last().expect("grouping set");
        ensure(
            number(first, "samples_per_binding")? == 1
                && number(last, "samples_per_binding")? == shared,
            "grouping rows are not in the declared order",
        )?;
        Ok(json!({
            "one_binding":self.free(basis,1,first)?,
            "shared_binding":self.free(basis,shared,last)?,
            "independent_scenarios":true,
            "handback_charged_once_per_scenario":true,
            "assumptions":[
                "Each scenario starts from its own grouping row; savings at one binding are not compounded with the shared binding.",
                "Free points and free donors are zero-cost bounds on the shared bottleneck only; the measured link cut and the original gate are preserved.",
                "Handback and quiet are charged once in each scenario's return window; the larger window still rules."
            ]
        }))
    }

    fn fifth_half(&self, basis: &Basis) -> Result<Option<Value>> {
        if self.name != "group" {
            return Ok(None);
        }
        let helper = basis.rate(basis.group, basis.repair)?;
        let four = mul(4, basis.link_cap, "four paths")?;
        let even = coverage_ppm(helper, four)?;
        let uniform = coverage_ppm(self.link, basis.link_cap)?;
        Ok(Some(json!({
            "model":"whole_group_only",
            "group_bytes":basis.group,
            "encoded_source_bytes":mul(2, basis.group, "encoded source")?,
            "fifth_half_share_bytes":basis.group,
            "helper_bps":helper,
            "quarter_path_cap_bps":basis.link_cap,
            "four_path_capacity_bps":four,
            "peak_link_bps":self.link,
            "even":coverage_json(basis.group, even)?,
            "uniform":coverage_json(basis.group, uniform)?,
            "assumes_independent_fifth_path":true,
            "requires_distinct_parity_with_either_helper":true,
            "failed_fifth_not_covered":true,
            "necessary_only":true,
            "no_bottleneck_credit":true,
            "assumptions":[
                "Coverage is the necessary-only lower bound, in ppm rounded up; rounding can only overstate the reserve.",
                "Even coverage compares one helper's whole-group demand with four quarter-rate paths; uniform coverage compares the measured busiest path with that same cap.",
                "The fifth parity is an independent source of information, not free local reads; it receives no credit against the shared or link gate.",
                "Storage is coverage/4 of the existing 4H; a full decodable copy over the same fraction costs coverage/2.",
                "An independent fifth path and distinct parity usable with either original helper are assumed; loss of the fifth case itself is not covered."
            ]
        })))
    }

    fn mbr(&self, basis: &Basis) -> Result<Option<Value>> {
        if self.name != "group" {
            return Ok(None);
        }
        let helper = basis.rate(basis.group, basis.repair)?;
        let mbr_helper = scale(helper, MBR_HELPER_NUM, MBR_HELPER_DEN, "MBR helper")?;
        let ideal_peak = scale(mbr_helper, 1, 4, "ideal MBR path")?;
        let baseline_storage = mul(4, basis.group, "four equal shares")?;
        let storage = scale(basis.group, MBR_STORAGE_NUM, MBR_STORAGE_DEN, "MBR storage")?;
        let extra_storage = sub(storage, baseline_storage, "MBR extra storage")?;
        let growth = scale(
            extra_storage,
            basis.growth,
            basis.logical,
            "MBR extra storage growth",
        )?;
        Ok(Some(json!({
            "model":"whole_group_only",
            "helper_ratio":"2/3",
            "storage_ratio":"4/3",
            "helper_bps":helper,
            "mbr_helper_bps":mbr_helper,
            "ideal_peak_per_path_bps":ideal_peak,
            "ideal_link_fits":ideal_peak<=basis.link_cap,
            "baseline_storage_bytes":baseline_storage,
            "mbr_storage_bytes":storage,
            "extra_storage_bytes":extra_storage,
            "extra_storage_at_growth_bps":growth,
            "non_amortised_storage":true,
            "citation":"Rashmi, Shah and Kumar, arXiv:1005.4178v2, I-B eq. (4): product-matrix MBR, k=d=2"
        })))
    }
}

fn coverage_ppm(required: u64, available: u64) -> Result<u64> {
    if required <= available {
        return Ok(0);
    }
    scale(
        sub(required, available, "coverage excess")?,
        1_000_000,
        required,
        "coverage ppm",
    )
}

fn coverage_json(h: u64, coverage: u64) -> Result<Value> {
    Ok(json!({
        "coverage_ppm":coverage,
        "reserve_of_4h_ppm":coverage.div_ceil(4),
        "reserve_storage_bytes":scale(h,coverage,1_000_000,"selective parity")?,
        "full_copy_over_fraction_ppm":coverage.div_ceil(2),
        "full_copy_over_fraction_bytes":scale(
            mul(2,h,"full decodable copy")?,
            coverage,
            1_000_000,
            "full copy over fraction"
        )?
    }))
}

/// Compute one arm's planning-only scale sensitivity from the verified price.
pub(super) fn assess(v: &Value, prior: &Value) -> Result<Value> {
    let basis = Basis::load(v, prior)?;
    let mut classes = Vec::new();
    for name in CLASSES {
        let Some(class) = Class::load(v, &basis, name)? else {
            continue;
        };
        let rows = class.rows(&basis)?;
        let control = &v["pricing"]["container"][name];
        ensure(
            rows[0]["shared_bps"] == number(control, "priority_bps")?
                && rows[0]["with_conversion_bps"] == number(control, "with_split_bps")?,
            "scale rows do not reproduce the one-binding per-sample screen",
        )?;
        let relief = class.relief(&basis, &rows)?;
        classes.push(json!({
            "class":class.name,
            "sample_bytes":class.sample,
            "body_bytes":class.body,
            "donor_bytes":class.donor,
            "written_bytes":class.written,
            "two_binds_bytes":mul(2,basis.bind,"two binds")?,
            "two_binds_bps":basis.rate(mul(2,basis.bind,"two binds")?,basis.repair)?,
            "catalog_and_walk_bytes":basis.fixed_walk,
            "catalog_and_walk_bps":basis.rate(basis.fixed_walk,basis.repair)?,
            "body_bps":basis.rate(class.body,basis.repair)?,
            "survey_bps":basis.rate(basis.survey,basis.repair)?,
            "grouping":rows,
            "relief":relief,
            "fifth_half_share":class.fifth_half(&basis)?,
            "mbr_sensitivity":class.mbr(&basis)?,
        }));
    }
    ensure(!classes.is_empty(), "no packed scale classes were priced")?;
    Ok(json!({
        "lanes":v["lanes"],
        "mode":v["mode"],
        "samples_per_binding_set":SAMPLES,
        "planning_only":true,
        "qualification":"none",
        "independence_proven":false,
        "verification_credit":"none",
        "denominator":{
            "history_bytes":basis.history,
            "logical_bytes":basis.logical,
            "repair_seconds":basis.repair,
            "handback_seconds":basis.handback,
            "usable_shared_150_bps":basis.shared_cap,
            "quarter_link_150_bps":basis.link_cap,
            "group_bytes":basis.group,
            "detached_shared_bps":basis.detached,
            "conversion_at_growth_bps":basis.conversion,
            "handback_bytes":basis.handback_bytes,
            "quiet_bytes":basis.quiet,
            "survey_bytes":basis.survey
        },
        "classes":classes,
        "assumptions":[
            "The samples-per-binding sweep is a planning sensitivity, not extra verification credit: every sample still needs its bound recovery binding, and handback keeps its own open.",
            "Only the two terminal-interruption binds are amortised; the two catalogs, route and witness walks, body bytes, partial opening and every quiet sweep stay per sample.",
            "The return window keeps the unchanged handback and quiet work; phase is the larger window; conversion at growth is added after that maximum, not amortised.",
            "Relief reports the one-binding and shared-binding scenarios independently; savings are not compounded and handback is charged once in each return window. Shared-only and link failures are separate; fits requires the original gate.",
            "Selective fifth parity is an independent source of information, not free local reads or free bottleneck capacity. It models a whole group fault only, assumes an independent fifth path and parity usable with either original helper, and does not cover failure of the fifth case.",
            "Fifth coverage is necessary-only and rounded up; reserve storage is coverage/4 of the existing 4H and a full decodable copy over the same fraction is coverage/2.",
            "MBR is a whole-group symmetric k=d=2 sensitivity: helper R'=ceil(2R/3) before any rounding and ideal peak ceil(R'/4). Only its ideal link fit is reported; storage, local reads and replacement/recheck are not credited to the shared gate.",
            "No generated sample, parity estimate or MBR projection establishes an independent device, channel, site or capacity."
        ]
    }))
}

#[cfg(test)]
#[path = "scale/tests.rs"]
mod tests;
