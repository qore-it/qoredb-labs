//! Synthetic necessary service and byte model for Triad cold layouts.
//! No timing, hardware, qualification or deployment claim.

use crate::plans::*;

#[derive(Clone, Debug, serde::Serialize)]
pub struct Row {
    pub pb: u128,
    pub profile: String,
    pub private: bool,
    pub small: u128,
    pub bulk: u128,
    pub layout: Layout,
    pub helpers: u32,
    pub committed: u128,
    pub metadata_base: u128,
    pub locator_bytes: u128,
    pub locator: u128,
    pub metadata_per_frame: u128,
    pub d_bytes: u128,
    pub m_bytes: u128,
    pub g_bps: u128,
    pub day_payload: u128,
    pub cold_bytes: u128,
    pub zone_fraction: (u128, u128),
    pub cold_zone: u128,
    pub home_bytes: u128,
    pub home_storage: u128,
    pub cold_storage: u128,
    pub stored_total: u128,
    pub cold_repair_read: u128,
    pub home_helper: u128,
    pub cold_helper: u128,
    pub source_link_bps: u128,
    pub independent_link_bps: u128,
    pub peak_source_read_bps: u128,
    pub peak_ingress_bps: u128,
    pub peak_target_write_bps: u128,
    pub independent_endpoints_pass: bool,
    pub source_link_cap_bps: u128,
    pub relocation_bps: u128,
    pub live_read_bps: u128,
    pub live_write_bps: u128,
    pub archive_read_bps: u128,
    pub archive_write_per_zone_bps: u128,
    pub archive_write_bps: u128,
    pub audit_bps: u128,
    pub home_restore_rate_7d_bps: u128,
    pub cold_restore_rate_7d_bps: u128,
    pub restore_incoming_bytes: u128,
    pub restore_target_bytes: u128,
    pub restore_incoming_bps: u128,
    pub restore_target_bps: u128,
    pub restore_total_bps: u128,
    pub urgent_floor_bps: u128,
    pub first_unit_bps: u128,
    pub urgent_topup_bps: u128,
    pub target_readback_bps: u128,
    pub shared_read_bps: u128,
    pub shared_write_bps: u128,
    pub shared_without_readback_bps: u128,
    pub shared_with_readback_bps: u128,
    pub shared_cap_bps: u128,
    pub shared_without_pass: bool,
    pub shared_with_pass: bool,
    pub source_link_pass: bool,
}

impl Row {
    pub fn key(&self) -> String {
        format!(
            "{}:{}:{:?}:{}:L{}",
            self.pb, self.profile, self.layout, self.helpers, self.locator_bytes
        )
    }
}

pub fn build_rows(plans: &Plans) -> Vec<Row> {
    let mut rows = Vec::new();
    for &pb in &plans.sizes_pb {
        for profile in profiles(plans) {
            for layout in LAYOUTS {
                let cases: &[u32] = if layout.detached() { &[3, 2] } else { &[0] };
                let locators: &[u128] = if layout.detached() {
                    &[0, LOCATOR_BYTES]
                } else {
                    &[0]
                };
                for &helpers in cases {
                    for &locator_bytes in locators {
                        rows.push(build_row(
                            plans,
                            pb,
                            &profile,
                            layout,
                            helpers,
                            locator_bytes,
                        ));
                    }
                }
            }
        }
    }
    rows
}

fn build_row(
    plans: &Plans,
    pb: u128,
    profile: &Profile,
    layout: Layout,
    helpers: u32,
    locator_bytes: u128,
) -> Row {
    let d = pb * PB;
    let day_payload = USEFUL_BPS * plans.hot_seconds;
    let cold = d.checked_sub(day_payload).expect("day fits history");
    let detached = layout.detached();
    let committed = profile.small / 2 + profile.bulk;
    let base = metadata_base(profile);
    let locator = if detached {
        locator_bytes * committed
    } else {
        0
    };
    let metadata_per_frame = base + locator;
    let m_bytes = metadata_per_frame * (d / USEFUL_PER_FRAME);
    let g_bps = USEFUL_BPS + FRAMES_PER_SEC * metadata_per_frame;
    let relocation_bps = ceil_div(d + m_bytes, RELOC_DIVISOR);
    let live_read_bps = QUERY_READ_BPS
        + LIVE_FIRST_PER_FRAME * (profile.small + profile.bulk)
        + 6 * g_bps
        + relocation_bps;
    let live_write_bps = 4 * g_bps + relocation_bps + 200 * (profile.small * DISCARD_PER_SMALL);
    let home_bytes = if detached {
        m_bytes + day_payload
    } else {
        d + m_bytes
    };
    let (zn, zd) = layout.zone_fraction();
    let (rn, rd) = layout.repair_read_fraction(helpers);
    let cold_zone = if detached {
        ceil_mul_div(cold, zn, zd)
    } else {
        0
    };
    let cold_repair_read = if detached {
        ceil_mul_div(cold, rn, rd)
    } else {
        0
    };
    let home_storage = HOT_COPIES * home_bytes;
    let cold_storage = COLD_ZONES * cold_zone;
    let stored_total = home_storage + cold_storage;
    let archive_read_bps = if detached { USEFUL_BPS } else { 0 };
    let archive_write_per_zone_bps = if detached {
        ceil_mul_div(USEFUL_BPS, zn, zd)
    } else {
        0
    };
    let archive_write_bps = COLD_ZONES * archive_write_per_zone_bps;
    let audit_bps = ceil_div(stored_total, plans.audit_seconds);
    let home_helper = ceil_div(home_bytes, HOME_HELPERS);
    let cold_helper = if detached {
        ceil_div(cold_repair_read, u128::from(helpers))
    } else {
        0
    };
    let source_link_bps =
        ceil_div(home_helper, plans.repair_seconds) + ceil_div(cold_helper, plans.repair_seconds);
    let independent_link_bps = ceil_div(home_helper.max(cold_helper), plans.repair_seconds);
    let source_link_cap_bps = plans.usable(plans.link_bps_per_pb) * pb;
    let home_restore_rate_7d_bps = ceil_div(home_bytes, plans.repair_seconds);
    let cold_restore_rate_7d_bps = ceil_div(cold_zone, plans.repair_seconds);
    let restore_incoming_bytes = home_bytes + cold_repair_read;
    let restore_target_bytes = home_bytes + cold_zone;
    let restore_incoming_bps =
        home_restore_rate_7d_bps + ceil_div(cold_repair_read, plans.repair_seconds);
    let restore_target_bps = home_restore_rate_7d_bps + cold_restore_rate_7d_bps;
    let restore_total_bps = restore_incoming_bps + restore_target_bps;
    let urgent_floor_bps = plans.unit_bytes / plans.unit_seconds;
    // Put the urgent unit on one actual target, never add two partial units.
    let first_unit_bps = if detached {
        cold_restore_rate_7d_bps
    } else {
        home_restore_rate_7d_bps
    };
    let urgent_topup_bps = urgent_floor_bps.saturating_sub(first_unit_bps);
    let target_readback_bps = restore_target_bps;
    let shared_read_bps = live_read_bps + archive_read_bps + audit_bps + restore_incoming_bps;
    let shared_write_bps = live_write_bps + archive_write_bps + restore_target_bps;
    let shared_without_readback_bps = shared_read_bps + shared_write_bps + urgent_topup_bps;
    let shared_with_readback_bps = shared_without_readback_bps + target_readback_bps;
    let shared_cap_bps = plans.usable(plans.shared_bps_per_pb) * pb;
    // Separate replacement endpoints, perfect balance, all point payload
    // at the older tier. A route sensitivity, not a universal lower bound.
    let cold_queries = if detached { QUERY_READ_BPS } else { 0 };
    let home_source = home_helper.div_ceil(plans.repair_seconds)
        + home_bytes.div_ceil(plans.audit_seconds)
        + (live_read_bps + archive_read_bps - cold_queries).div_ceil(HOME_HELPERS);
    let cold_source = if detached {
        cold_helper.div_ceil(plans.repair_seconds)
            + cold_zone.div_ceil(plans.audit_seconds)
            + cold_queries.div_ceil(u128::from(helpers))
    } else {
        0
    };
    let peak_source_read_bps = home_source.max(cold_source);
    let peak_ingress_bps =
        home_restore_rate_7d_bps.max(cold_repair_read.div_ceil(plans.repair_seconds));
    let peak_target_write_bps = (home_restore_rate_7d_bps + g_bps)
        .max(cold_restore_rate_7d_bps + archive_write_per_zone_bps);
    let independent_endpoints_pass = peak_source_read_bps
        <= pb * plans.usable(plans.source_bps_per_pb)
        && peak_ingress_bps <= pb * plans.usable(plans.ingress_bps_per_pb)
        && peak_target_write_bps <= pb * plans.usable(plans.target_bps_per_pb);
    Row {
        pb,
        profile: profile.key.clone(),
        private: profile.private,
        small: profile.small,
        bulk: profile.bulk,
        layout,
        helpers,
        committed,
        metadata_base: base,
        locator_bytes: if detached { locator_bytes } else { 0 },
        locator,
        metadata_per_frame,
        d_bytes: d,
        m_bytes,
        g_bps,
        day_payload,
        cold_bytes: cold,
        zone_fraction: (zn, zd),
        cold_zone,
        home_bytes,
        home_storage,
        cold_storage,
        stored_total,
        cold_repair_read,
        home_helper,
        cold_helper,
        source_link_bps,
        independent_link_bps,
        peak_source_read_bps,
        peak_ingress_bps,
        peak_target_write_bps,
        independent_endpoints_pass,
        source_link_cap_bps,
        relocation_bps,
        live_read_bps,
        live_write_bps,
        archive_read_bps,
        archive_write_per_zone_bps,
        archive_write_bps,
        audit_bps,
        home_restore_rate_7d_bps,
        cold_restore_rate_7d_bps,
        restore_incoming_bytes,
        restore_target_bytes,
        restore_incoming_bps,
        restore_target_bps,
        restore_total_bps,
        urgent_floor_bps,
        first_unit_bps,
        urgent_topup_bps,
        target_readback_bps,
        shared_read_bps,
        shared_write_bps,
        shared_without_readback_bps,
        shared_with_readback_bps,
        shared_cap_bps,
        shared_without_pass: shared_without_readback_bps <= shared_cap_bps,
        shared_with_pass: shared_with_readback_bps <= shared_cap_bps,
        source_link_pass: source_link_bps <= source_link_cap_bps,
    }
}
