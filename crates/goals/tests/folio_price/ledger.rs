//! Exact rational ledger for the folio service model (integer-only scaling).

pub const PPM: u128 = 1_000_000;
pub const SCALE: u128 = 5_225_472_000; // lcm of all ledger denominators
pub const LINK_SCALE: u128 = 2 * SCALE;

pub const SMALL: u128 = 1800;
pub const BULK: u128 = 1;
pub const COMMITTED: u128 = SMALL / 2 + BULK;
pub const PRIVATE_INSERTIONS: u128 = SMALL / 4;
pub const FRAMES_PER_SEC: u128 = 100;
pub const OLD_POINT_BPS: u128 = 200_000_000;
pub const POINT_ANSWERS: u128 = 200_000;
pub const RECEIPT_CHECKS: u128 = 180_100;
pub const SECTOR_BYTES: u128 = 512;
pub const PAYLOAD_PER_PB: u128 = 1_000_000_000_000_000;
pub const FRAME_USEFUL: u128 = 1_000_000;
pub const RELOC_DIVISOR: u128 = 86_400_000;

pub const X0: u128 = 900 * 1024 + 100_352 + 57_600;
pub const P1: u128 = COMMITTED * SECTOR_BYTES * PPM / 2; // 901*512/(6p) = P1/(3q), q in ppm
pub const Y0: u128 = (SMALL + BULK) * SECTOR_BYTES * PPM / 4; // 1801*512/(4r) = Y0/q
pub const T1: u128 = P1 + 3 * Y0; // (X+Y) q-term numerator over 3q

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyMode {
    Cyclic,
    Aligned,
}

#[derive(Clone, Debug)]
pub struct Params {
    pub g: u128,
    pub h: u128,
    pub sizes_pb: Vec<u128>,
    pub audit_seconds: u128,
    pub repair_seconds: u128,
    pub unit_bytes: u128,
    pub unit_seconds: u128,
    pub reserve_percent: u128,
    pub shared_bps_per_pb: u128,
    pub link_bps_per_pb: u128,
    pub range_bps: u128,
    pub search_qps: u128,
}

fn field_u128(value: &serde_json::Value, key: &str) -> u128 {
    value[key]
        .as_u64()
        .unwrap_or_else(|| panic!("missing u64 plan field {key}")) as u128
}

impl Params {
    pub fn from_plans(repair: &[u8], frontier: &[u8]) -> Self {
        let repair: serde_json::Value = serde_json::from_slice(repair).expect("valid repair plan");
        let frontier: serde_json::Value =
            serde_json::from_slice(frontier).expect("valid frontier plan");
        assert_eq!(repair["schema"], "qoredb-repair/study/v1");
        assert_eq!(frontier["schema"], "qoredb-goals/frontier-space/v1");

        let payload_bps = field_u128(&frontier, "payload_bps");
        assert_eq!(payload_bps, 100_000_000);
        let small_values = frontier["mix_small"].as_array().expect("mix_small");
        assert!(small_values.iter().any(|v| v.as_u64() == Some(1800)));

        let metadata_base = 128 * (SMALL + BULK) + 32 * COMMITTED + 128 * PRIVATE_INSERTIONS;
        assert_eq!(metadata_base, 316_960);
        let locator = 48 * COMMITTED;
        assert_eq!(locator, 43_248);
        let metadata_paid = metadata_base + locator;
        assert_eq!(metadata_paid, 360_208);
        let g = payload_bps + FRAMES_PER_SEC * metadata_paid;
        assert_eq!(g, 136_020_800);

        let sizes_pb: Vec<u128> = repair["sizes_pb"]
            .as_array()
            .expect("sizes_pb")
            .iter()
            .map(|v| v.as_u64().expect("size") as u128)
            .collect();
        assert_eq!(sizes_pb, vec![2, 10]);
        let reserve_percent = field_u128(&repair, "reserve_percent");
        assert_eq!(reserve_percent, 20);
        assert_eq!(field_u128(&frontier, "reserve_pct"), reserve_percent);
        let shared_bps_per_pb = field_u128(&repair, "shared_bps_per_pb");
        assert_eq!(shared_bps_per_pb, 5_000_000_000);
        assert_eq!(field_u128(&frontier, "pool_bps_pb"), shared_bps_per_pb);
        let link_bps_per_pb = field_u128(&repair, "link_bps_per_pb");
        assert_eq!(link_bps_per_pb, 1_000_000_000);
        assert_eq!(field_u128(&frontier, "link_bps_pb"), link_bps_per_pb);

        let audit_seconds = field_u128(&repair, "audit_seconds");
        assert_eq!(audit_seconds, 2_592_000);
        assert_eq!(field_u128(&frontier, "audit_seconds"), audit_seconds);
        let repair_seconds = field_u128(&repair, "repair_seconds");
        assert_eq!(repair_seconds, 604_800);
        assert_eq!(field_u128(&frontier, "repair_seconds"), repair_seconds);
        let hot_seconds = field_u128(&repair, "hot_seconds");
        assert_eq!(hot_seconds, 86_400);
        assert_eq!(field_u128(&frontier, "hot_seconds"), hot_seconds);
        let h = hot_seconds * g;
        assert_eq!(h, 11_752_197_120_000);

        let range_bps = field_u128(&frontier, "range_bps");
        assert_eq!(range_bps, 64_000_000);
        let search_qps = field_u128(&frontier, "search_qps");
        assert_eq!(search_qps, 100);
        assert_eq!(field_u128(&frontier, "point_bps"), OLD_POINT_BPS);
        assert_eq!(field_u128(&repair, "unit_bytes"), 450_000_000_000);
        assert_eq!(field_u128(&repair, "unit_seconds"), 900);

        Params {
            g,
            h,
            sizes_pb,
            audit_seconds,
            repair_seconds,
            unit_bytes: field_u128(&repair, "unit_bytes"),
            unit_seconds: field_u128(&repair, "unit_seconds"),
            reserve_percent,
            shared_bps_per_pb,
            link_bps_per_pb,
            range_bps,
            search_qps,
        }
    }

    pub fn usable(&self, rate: u128) -> u128 {
        rate * (100 - self.reserve_percent) / 100
    }

    pub fn shared_cap_bps(&self, pb: u128) -> u128 {
        self.usable(self.shared_bps_per_pb) * pb
    }

    pub fn link_cap_bps(&self, pb: u128) -> u128 {
        self.usable(self.link_bps_per_pb) * pb
    }

    pub fn old_frames(&self, pb: u128) -> u128 {
        let payload = pb * PAYLOAD_PER_PB;
        let total_frames = payload / FRAME_USEFUL;
        let hot_frames = (self.h / self.g) * FRAMES_PER_SEC;
        assert_eq!(hot_frames, 8_640_000);
        total_frames - hot_frames
    }

    pub fn relocation(&self, pb: u128) -> u128 {
        let payload = pb * PAYLOAD_PER_PB;
        // Movement is based on 1.360208 * payload; ceil once.
        (payload * 1_360_208).div_ceil(1_000_000 * RELOC_DIVISOR)
    }

    pub fn base_live_with_old_point(&self, pb: u128) -> u128 {
        OLD_POINT_BPS
            + 6400 * (SMALL + BULK)
            + 10 * self.g
            + 200 * SMALL * 250
            + 2 * self.relocation(pb)
    }
}

pub fn mask_has(mask: u8, class: u8) -> bool {
    (mask >> class) & 1 != 0
}

pub fn point_sectors(mode: BodyMode, hit_p: bool) -> u128 {
    match (mode, hit_p) {
        (_, false) => 3,
        (BodyMode::Cyclic, true) => 5,
        (BodyMode::Aligned, true) => 9,
    }
}

pub fn retry_sectors(hit_r: bool) -> u128 {
    if hit_r { 3 } else { 1 }
}

pub fn point_read_bps(mode: BodyMode, hit_p: bool) -> u128 {
    POINT_ANSWERS * SECTOR_BYTES * point_sectors(mode, hit_p)
}

pub fn retry_read_bps(hit_r: bool) -> u128 {
    RECEIPT_CHECKS * SECTOR_BYTES * retry_sectors(hit_r)
}

fn scale_div(den: u128) -> u128 {
    assert_eq!(SCALE % den, 0, "unsupported bill denominator {den}");
    SCALE / den
}

fn link_scale_div(den: u128) -> u128 {
    assert_eq!(LINK_SCALE % den, 0, "unsupported link denominator {den}");
    LINK_SCALE / den
}

/// bill(q) = (a0 + a1/q) / SCALE, with common occupancy q in ppm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bill {
    pub a0: u128,
    pub a1: u128,
}

impl Bill {
    pub fn numerator_at(&self, q: u128) -> u128 {
        self.a0 * q + self.a1
    }
}

pub fn bill_coeffs(
    params: &Params,
    pb: u128,
    mask_p: u8,
    mask_r: u8,
    class: u8,
    mode: BodyMode,
    range_factor: u128,
) -> Bill {
    let f = params.old_frames(pb);
    let hit_p = mask_has(mask_p, class);
    let hit_r = mask_has(mask_r, class);
    let mp = u128::from(mask_p.count_ones());
    let mr = u128::from(mask_r.count_ones());
    let t = params.repair_seconds;
    let month = params.audit_seconds;

    let live = params.base_live_with_old_point(pb) - OLD_POINT_BPS
        + point_read_bps(mode, hit_p)
        + retry_read_bps(hit_r);
    let range = params.range_bps * range_factor;

    let mut a0 = (live + range + params.g) * SCALE;
    let mut a1 = 0u128;
    a0 += 3 * params.h * scale_div(t);
    a0 += 4 * params.h * scale_div(month);

    // Archive write plus readback: 2*(7/3)*100*(X+Y).
    a0 += 1400 * X0 * scale_div(3);
    a1 += 1400 * T1 * scale_div(9);

    // Cold audit: (7/3)*F*(X+Y)/month; home audit is in 4H/month above.
    a0 += 7 * f * X0 * scale_div(3 * month);
    a1 += 7 * f * T1 * scale_div(9 * month);

    // Replacement site target write plus readback: 2*(7/48)*F*(X+Y).
    a0 += 7 * f * X0 * scale_div(24 * t);
    a1 += 7 * f * T1 * scale_div(72 * t);

    // Cold sources: affected quarter reads 3/4 normally, or 11/12 on the
    // one line in 1/m that also lost its second helper.
    a0 += 3 * f * X0 * scale_div(16 * t);
    if hit_p {
        a0 += f * X0 * scale_div(24 * t * mp);
    }
    a1 += f * P1 * scale_div(16 * t);
    if hit_p {
        a1 += f * P1 * scale_div(72 * t * mp);
    }
    a1 += 3 * f * Y0 * scale_div(16 * t);
    if hit_r {
        a1 += f * Y0 * scale_div(24 * t * mr);
    }

    Bill { a0, a1 }
}

pub fn bill_fits(bill: &Bill, q: u128, cap: u128) -> bool {
    bill.numerator_at(q) <= cap * SCALE * q
}

pub fn first_affordable_ppm(bill: &Bill, cap: u128, max_ppm: u128) -> Option<u128> {
    let cap_scaled = cap * SCALE;
    if cap_scaled <= bill.a0 {
        return None;
    }
    let denom = cap_scaled - bill.a0;
    let q = bill.a1.div_ceil(denom);
    (q <= max_ppm).then_some(q)
}

#[derive(Clone, Debug)]
pub struct LinkTerms {
    pub home_l0: u128,
    pub classes: [[u128; 2]; 5],
}

pub fn link_terms(params: &Params, pb: u128, mask_p: u8, mask_r: u8, class: u8) -> LinkTerms {
    let f = params.old_frames(pb);
    let mp = u128::from(mask_p.count_ones());
    let mr = u128::from(mask_r.count_ones());
    let t = params.repair_seconds;
    let home_l0 = params.h * link_scale_div(2 * t);

    let mut classes = [[0u128; 2]; 5];
    for (c, entry) in classes.iter_mut().enumerate() {
        let c = c as u8;
        let mut l0 = 0u128;
        let mut l1 = 0u128;
        if mask_has(mask_p, c) {
            if c == class {
                l0 += f * X0 * 11 * link_scale_div(96 * mp * t);
                l1 += f * P1 * 11 * link_scale_div(288 * mp * t);
            } else {
                l0 += f * X0 * link_scale_div(16 * mp * t);
                l1 += f * P1 * link_scale_div(48 * mp * t);
            }
        }
        if mask_has(mask_r, c) {
            if c == class {
                l1 += f * Y0 * 11 * link_scale_div(96 * mr * t);
            } else {
                l1 += f * Y0 * link_scale_div(16 * mr * t);
            }
        }
        *entry = [l0, l1];
    }
    LinkTerms { home_l0, classes }
}

pub fn max_link_numerator(terms: &LinkTerms, q: u128) -> u128 {
    let mut best = terms.home_l0 * q;
    for &[l0, l1] in &terms.classes {
        best = best.max(l0 * q + l1);
    }
    best
}

pub fn urgent_450gb(params: &Params, pb: u128) -> (u128, bool, bool, u128) {
    let required = params.unit_bytes / params.unit_seconds; // 500 MB/s
    assert_eq!(params.unit_bytes % params.unit_seconds, 0);
    let f = params.old_frames(pb);
    let q = PPM;
    let c_num = f * (3 * q * X0 + T1);
    let c_den = 3 * q;
    let cold_rate_num = 7 * c_num;
    let cold_rate_den = 48 * params.repair_seconds * c_den;
    let cold_rate = cold_rate_num.div_ceil(cold_rate_den);
    let cold_pass = cold_rate_num >= required * cold_rate_den;

    let home_rate_num = params.h;
    let home_rate_den = params.repair_seconds;
    let home_pass = home_rate_num >= required * home_rate_den;
    let topup_den = home_rate_den;
    let topup_num = (required * home_rate_den).saturating_sub(home_rate_num);
    let topup = topup_num.div_ceil(topup_den);
    (cold_rate, cold_pass, home_pass, topup)
}
