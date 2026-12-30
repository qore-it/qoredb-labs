//! Service pricing under strict loss-class bills and Folio controls.

use serde_json::{Value, json};

use super::layout::{
    Aggregate, KEY_FACTOR, RESIDENT_BUDGET_BYTES, aggregate, bounded_nav_reads, depth_row,
};
use super::ledger::{
    BodyMode, LINK_SCALE, OLD_POINT_BPS, POINT_ANSWERS, PPM, Params, SCALE, SECTOR_BYTES,
    bill_coeffs, bill_fits, first_affordable_ppm, link_terms, max_link_numerator, urgent_450gb,
};

pub const PRICE_DEPTHS: [u64; 5] = [24, 31, 32, 384, 1536];
const NAMED_P: u8 = 15;
const NAMED_R: u8 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charge {
    Direct,
    AuditOnly,
    Stress,
}

#[derive(Clone, Copy, Debug)]
pub struct Extra {
    pub direct_bps: u128,
    pub install_bps: u128,
    pub audit_bps: u128,
    pub repair_bps: u128,
    pub direct_a0: u128,
    pub install_a0: u128,
    pub audit_a0: u128,
    pub repair_a0: u128,
}

impl Extra {
    fn a0(&self, charge: Charge) -> u128 {
        match charge {
            Charge::Direct => self.direct_a0,
            Charge::AuditOnly => self.direct_a0 + self.audit_a0,
            Charge::Stress => self.direct_a0 + self.install_a0 + self.audit_a0 + self.repair_a0,
        }
    }
    fn link_bps(&self, charge: Charge) -> u128 {
        match charge {
            Charge::Direct => 0,
            Charge::AuditOnly => self.audit_bps,
            Charge::Stress => self.install_bps + self.audit_bps + self.repair_bps,
        }
    }
    fn stress_bps(&self) -> u128 {
        self.install_bps + self.audit_bps + self.repair_bps
    }
}

fn extra_for(params: &Params, nav_bytes: u128, direct_sectors: u64) -> Extra {
    let week = params.repair_seconds;
    let month = params.audit_seconds;
    assert_eq!(SCALE % week, 0);
    assert_eq!(SCALE % month, 0);
    let direct_bps = POINT_ANSWERS * SECTOR_BYTES * u128::from(direct_sectors);
    let install_bps = (2 * nav_bytes).div_ceil(week);
    let audit_bps = nav_bytes.div_ceil(month);
    let repair_bps = nav_bytes.div_ceil(week);
    Extra {
        direct_bps,
        install_bps,
        audit_bps,
        repair_bps,
        direct_a0: direct_bps * SCALE,
        install_a0: (2 * nav_bytes) * (SCALE / week),
        audit_a0: nav_bytes * (SCALE / month),
        repair_a0: nav_bytes * (SCALE / week),
    }
}

#[derive(Clone, Copy)]
struct Screen<'a> {
    params: &'a Params,
    pb: u128,
    mode: BodyMode,
    range: u128,
}

fn screen_bill(
    case: Screen,
    p: u8,
    r: u8,
    class: u8,
    extra: &Extra,
    charge: Charge,
) -> super::ledger::Bill {
    let base = bill_coeffs(case.params, case.pb, p, r, class, case.mode, case.range);
    super::ledger::Bill {
        a0: base.a0 + extra.a0(charge),
        a1: base.a1,
    }
}

fn bill_bps(bill: &super::ledger::Bill, q: u128) -> u128 {
    bill.numerator_at(q).div_ceil(SCALE * q)
}

fn residual_i64(cap: u128, peak: u128) -> i64 {
    i64::try_from(cap as i128 - peak as i128).expect("residual fits i64")
}

fn link_fits(
    case: Screen,
    p: u8,
    r: u8,
    class: u8,
    extra: &Extra,
    charge: Charge,
    q: u128,
) -> bool {
    let cap = case.params.link_cap_bps(case.pb);
    let terms = link_terms(case.params, case.pb, p, r, class);
    let numerator = max_link_numerator(&terms, q) + extra.link_bps(charge) * LINK_SCALE * q;
    numerator <= cap * LINK_SCALE * q
}

fn placement_fits(case: Screen, p: u8, r: u8, extra: &Extra, charge: Charge, q: u128) -> bool {
    let cap = case.params.shared_cap_bps(case.pb);
    (0..5u8).all(|class| {
        let bill = screen_bill(case, p, r, class, extra, charge);
        bill_fits(&bill, q, cap) && link_fits(case, p, r, class, extra, charge, q)
    })
}

fn placement_first(case: Screen, p: u8, r: u8, extra: &Extra, charge: Charge) -> Option<u128> {
    if !placement_fits(case, p, r, extra, charge, PPM) {
        return None;
    }
    let mut lo = 1u128;
    let mut hi = PPM;
    while lo < hi {
        let mid = (lo + hi) / 2;
        if placement_fits(case, p, r, extra, charge, mid) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    assert!(lo == 1 || !placement_fits(case, p, r, extra, charge, lo - 1));
    Some(lo)
}

fn best_placement(case: Screen, extra: &Extra, charge: Charge) -> Value {
    let cap = case.params.shared_cap_bps(case.pb);
    let mut best_peak = u128::MAX;
    let mut best = (0u8, 0u8);
    let mut fitting = 0u64;
    for p in 1..=31u8 {
        for r in 1..=31u8 {
            let mut peak = 0u128;
            for class in 0..5u8 {
                let bill = screen_bill(case, p, r, class, extra, charge);
                peak = peak.max(bill.numerator_at(PPM));
            }
            let fits = placement_fits(case, p, r, extra, charge, PPM);
            fitting += u64::from(fits);
            if peak < best_peak || (peak == best_peak && (p, r) < best) {
                best_peak = peak;
                best = (p, r);
            }
        }
    }
    let peak_bps = best_peak.div_ceil(SCALE * PPM);
    let full_fit = placement_fits(case, best.0, best.1, extra, charge, PPM);
    let first = placement_first(case, best.0, best.1, extra, charge);
    json!({
        "p": best.0, "r": best.1, "full_fit_count": fitting,
        "full_fit_includes_links": true,
        "full_fit": full_fit,
        "best_peak_bps": peak_bps,
        "full_residual_bps": residual_i64(cap, peak_bps),
        "first_common_ppm": first,
        "peak_bps_at_first": first.map(|q| {
            (0..5u8).map(|class| {
                bill_bps(&screen_bill(case, best.0, best.1, class, extra, charge), q)
            }).max().unwrap_or(0)
        })
    })
}

fn named_loss_table(params: &Params, pb: u128, mode: BodyMode, range: u128) -> Value {
    let frames = params.old_frames(pb);
    let keys = u128::from(KEY_FACTOR) * frames / 24;
    let nav_one = keys * depth_row(24).nav_total_bytes as u128;
    let extra = extra_for(params, nav_one, 1);
    let cap = params.shared_cap_bps(pb);
    let case = Screen {
        params,
        pb,
        mode,
        range,
    };
    let mut classes = Vec::new();
    let mut base_peak = 0u128;
    let mut direct_peak = 0u128;
    let mut audit_peak = 0u128;
    let mut stress_peak = 0u128;
    for class in 0..5u8 {
        let base = bill_coeffs(params, pb, NAMED_P, NAMED_R, class, mode, range);
        let direct_bill = screen_bill(case, NAMED_P, NAMED_R, class, &extra, Charge::Direct);
        let audit_bill = screen_bill(case, NAMED_P, NAMED_R, class, &extra, Charge::AuditOnly);
        let stress_bill = screen_bill(case, NAMED_P, NAMED_R, class, &extra, Charge::Stress);
        let base_bps = bill_bps(&base, PPM);
        let direct_bps = bill_bps(&direct_bill, PPM);
        let audit_bps = bill_bps(&audit_bill, PPM);
        let stress_bps = bill_bps(&stress_bill, PPM);
        base_peak = base_peak.max(base_bps);
        direct_peak = direct_peak.max(direct_bps);
        audit_peak = audit_peak.max(audit_bps);
        stress_peak = stress_peak.max(stress_bps);
        classes.push(json!({
            "class": class,
            "hit_p": super::ledger::mask_has(NAMED_P, class),
            "hit_r": super::ledger::mask_has(NAMED_R, class),
            "base_bps": base_bps,
            "direct_bps": direct_bps,
            "audit_only_bps": audit_bps,
            "stress_bps": stress_bps,
            "base_fit": base_bps <= cap,
            "direct_fit": direct_bps <= cap,
            "audit_only_fit": audit_bps <= cap,
            "stress_fit": stress_bps <= cap,
            "direct_link_fit": link_fits(case, NAMED_P, NAMED_R, class, &extra, Charge::Direct, PPM),
            "audit_only_link_fit": link_fits(case, NAMED_P, NAMED_R, class, &extra, Charge::AuditOnly, PPM),
            "stress_link_fit": link_fits(case, NAMED_P, NAMED_R, class, &extra, Charge::Stress, PPM),
            "direct_first_ppm": first_affordable_ppm(&direct_bill, cap, PPM),
            "audit_only_first_ppm": first_affordable_ppm(&audit_bill, cap, PPM),
            "stress_first_ppm": first_affordable_ppm(&stress_bill, cap, PPM)
        }));
    }
    let residual_direct = cap as i128 - direct_peak as i128;
    let residual_audit = cap as i128 - audit_peak as i128;
    let residual_stress = cap as i128 - stress_peak as i128;
    let fallback_extra_bytes = 3 * SECTOR_BYTES;
    let retry_max = |residual: i128| {
        if residual > 0 {
            (residual as u128) / SECTOR_BYTES
        } else {
            0
        }
    };
    let scan_max = |residual: i128| {
        if residual > 0 {
            (residual as u128) / fallback_extra_bytes
        } else {
            0
        }
    };
    let direct_retry = retry_max(residual_direct);
    let audit_retry = retry_max(residual_audit);
    json!({
        "pb": pb, "body_cyclic": mode == BodyMode::Cyclic, "range": range,
        "p": NAMED_P, "r": NAMED_R,
        "cap_bps": cap,
        "base_peak_bps": base_peak,
        "direct_peak_bps": direct_peak,
        "audit_only_peak_bps": audit_peak,
        "stress_peak_bps": stress_peak,
        "base_residual_bps": residual_i64(cap, base_peak),
        "direct_residual_bps": i64::try_from(residual_direct).unwrap(),
        "audit_only_residual_bps": i64::try_from(residual_audit).unwrap(),
        "stress_residual_bps": i64::try_from(residual_stress).unwrap(),
        "base_fit_full": base_peak <= cap,
        "direct_fit_full": direct_peak <= cap,
        "audit_only_fit_full": audit_peak <= cap,
        "stress_fit_full": stress_peak <= cap,
        "direct_first_common_ppm": placement_first(case, NAMED_P, NAMED_R, &extra, Charge::Direct),
        "audit_only_first_common_ppm": placement_first(case, NAMED_P, NAMED_R, &extra, Charge::AuditOnly),
        "stress_first_common_ppm": placement_first(case, NAMED_P, NAMED_R, &extra, Charge::Stress),
        "direct_extra_read_bps": extra.direct_bps,
        "audit_bps": extra.audit_bps,
        "install_stress_bps": extra.install_bps,
        "repair_stress_bps": extra.repair_bps,
        "stress_note": "stress_install_repair charges one copy write+verify and repair read weekly; stress scenario, not a necessary lower bound",
        "direct_max_degraded_retry_lookups_per_s": direct_retry,
        "direct_max_degraded_scan_lookups_per_s": scan_max(residual_direct),
        "direct_assumes_all_200k_degraded": direct_retry >= POINT_ANSWERS,
        "audit_only_max_degraded_retry_lookups_per_s": audit_retry,
        "audit_only_assumes_all_200k_degraded": audit_retry >= POINT_ANSWERS,
        "classes": classes
    })
}

fn storage_row(params: &Params, pb: u64, depth: u64, agg: &Aggregate) -> Value {
    let row = depth_row(depth);
    let nav_bytes = agg.nav_total_one as u128;
    let direct_sectors = bounded_nav_reads(row.nav_pages);
    let extra = extra_for(params, nav_bytes, direct_sectors);
    let extra_fallback_sectors = row.selector_pages.saturating_sub(1);
    let degraded_fallback_bps = POINT_ANSWERS * SECTOR_BYTES * u128::from(extra_fallback_sectors);
    let degraded_retry_bps = extra.direct_bps * 2;
    let refused = row.fallback_status == "refused";
    json!({
        "pb": pb, "depth": depth, "versions": agg.versions, "keys": agg.keys,
        "nav_pages_per_key": row.nav_pages, "nav_entry_bytes": row.nav_entry_bytes,
        "selector_page_bytes": row.selector_total_bytes,
        "resident_clock_bytes_per_key": row.resident_clock_bytes,
        "nav_aux_one_copy_bytes": agg.nav_total_one,
        "nav_aux_four_copies_bytes": agg.nav_total_four,
        "selector_bytes_one_copy": agg.selector_total_one,
        "selector_bytes_four_copies": agg.selector_total_four,
        "resident_clock_one_copy": agg.resident_clock_one,
        "resident_clock_four_copies": agg.resident_clock_four,
        "page_colours_floor_bits_one_copy": agg.page_colours_floor_bits_one,
        "page_colours_floor_bits_four_copies": agg.page_colours_floor_bits_four,
        "page_colours_floor_one_copy": agg.page_colours_floor_one,
        "page_colours_floor_four_copies": agg.page_colours_floor_four,
        "page_colours_rounding": "aggregate bits across all keys, then div_ceil(8)",
        "nav_exceeds_resident_budget": agg.nav_exceeds_resident,
        "resident_clock_exceeds_resident_budget": agg.resident_exceeds_resident,
        "page_colours_one_exceeds_resident": agg.page_colours_one_exceeds_resident,
        "page_colours_four_exceeds_resident": agg.page_colours_four_exceeds_resident,
        "status": row.fallback_status,
        "refused": refused,
        "direct_nav_sectors_per_lookup": direct_sectors,
        "direct_read_bps": extra.direct_bps,
        "degraded_retry_bps": degraded_retry_bps,
        "degraded_fallback_extra_bps": degraded_fallback_bps,
        "audit_bps": extra.audit_bps,
        "install_stress_bps": extra.install_bps,
        "repair_stress_bps": extra.repair_bps,
        "stress_copy_twice_note": "installation and weekly repair charge an entire copy twice; stress scenario, not a necessary lower bound",
        "direct_plus_audit_bps": extra.direct_bps + extra.audit_bps,
        "direct_plus_stress_bps": extra.direct_bps + extra.stress_bps(),
        "resident_budget_bytes": RESIDENT_BUDGET_BYTES
    })
}

pub fn build(params: &Params) -> Value {
    let mut storage = Vec::new();
    let mut placement_screens = Vec::new();
    let mut deep_fallback = Vec::new();
    let mut named = Vec::new();
    let mut urgent = Vec::new();
    for pb_u in &params.sizes_pb {
        let pb = u64::try_from(*pb_u).expect("PB size fits u64");
        for depth in PRICE_DEPTHS {
            let agg = aggregate(pb, depth);
            storage.push(storage_row(params, pb, depth, &agg));
        }
        let frames = params.old_frames(u128::from(pb));
        let keys24 = u128::from(KEY_FACTOR) * frames / 24;
        let nav24 = keys24 * depth_row(24).nav_total_bytes as u128;
        let extra24 = extra_for(params, nav24, 1);
        for (mode_name, mode) in [("cyclic", BodyMode::Cyclic), ("aligned", BodyMode::Aligned)] {
            for range in [1u128, 3] {
                let case = Screen {
                    params,
                    pb: u128::from(pb),
                    mode,
                    range,
                };
                placement_screens.push(json!({
                    "pb": pb, "body": mode_name, "range": range,
                    "cap_bps": params.shared_cap_bps(u128::from(pb)),
                    "link_cap_bps": params.link_cap_bps(u128::from(pb)),
                    "direct_only": best_placement(case, &extra24, Charge::Direct),
                    "audit_only": best_placement(case, &extra24, Charge::AuditOnly),
                    "stress_install_repair": best_placement(case, &extra24, Charge::Stress)
                }));
            }
        }
        let keys384 = u128::from(KEY_FACTOR) * frames / 384;
        let nav384 = keys384 * depth_row(384).nav_total_bytes as u128;
        let fallback_extra = extra_for(params, nav384, 13);
        let fallback_case = Screen {
            params,
            pb: u128::from(pb),
            mode: BodyMode::Cyclic,
            range: 3,
        };
        deep_fallback.push(json!({
            "pb": pb, "depth": 384, "direct_nav_sectors": 13,
            "nav_aux_one_copy_bytes": nav384,
            "audit_bps": fallback_extra.audit_bps,
            "install_stress_bps": fallback_extra.install_bps,
            "repair_stress_bps": fallback_extra.repair_bps,
            "audit_only_placement": best_placement(fallback_case, &fallback_extra, Charge::AuditOnly)
        }));
        named.push(named_loss_table(
            params,
            u128::from(pb),
            BodyMode::Cyclic,
            3,
        ));
        let (cold_rate, cold_pass, home_pass, topup) = urgent_450gb(params, u128::from(pb));
        urgent.push(json!({
            "pb": pb,
            "cold_at_full_bps": cold_rate,
            "cold_sufficient": cold_pass,
            "home_sufficient": home_pass,
            "home_topup_if_assigned_bps": topup
        }));
    }
    json!({
        "service": {
            "pb": [2, 10],
            "planned_point_answers_per_s": POINT_ANSWERS,
            "sector_bytes": SECTOR_BYTES,
            "old_point_bps": OLD_POINT_BPS,
            "reserve_percent": params.reserve_percent,
            "range_bps": params.range_bps,
            "repair_seconds": params.repair_seconds,
            "audit_seconds": params.audit_seconds,
            "resident_budget_bytes": RESIDENT_BUDGET_BYTES,
            "key_factor": KEY_FACTOR,
            "unit_bytes": params.unit_bytes,
            "unit_seconds": params.unit_seconds,
            "search_qps": params.search_qps,
            "depth_focus": [24, 31, 32, 384, 1536]
        },
        "urgent_450gb": urgent,
        "storage_and_reads": storage,
        "named_loss_classes": named,
        "placement_screens": placement_screens,
        "deep_fallback": deep_fallback,
        "constants": {
            "extra_direct_sector_bps": POINT_ANSWERS * SECTOR_BYTES,
            "audit_only_note": "decisive lower bound: Folio base plus one direct sector and one monthly audit read",
            "stress_note": "stress_install_repair charges one copy write+verify and repair read weekly; stress scenario, not a necessary lower bound",
            "loss_class_rule": "worst of five GF(4) parallel classes, never one class paying another; links checked at queried occupancy"
        }
    })
}
