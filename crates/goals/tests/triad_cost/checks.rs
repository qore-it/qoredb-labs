//! Independent arithmetic cross-checks for Triad cost rows.

use crate::model::Row;
use crate::plans::*;

#[derive(Clone, Debug)]
pub struct Checks {
    pub rows: usize,
    pub urgent_topup_rows: usize,
}

pub fn crosscheck(plans: &Plans, rows: &[Row]) -> Checks {
    let mut checks = Checks {
        rows: rows.len(),
        urgent_topup_rows: 0,
    };
    assert_eq!(rows.len(), plans.sizes_pb.len() * 6 * 13);
    for row in rows {
        let detached = row.layout.detached();
        assert_eq!(row.committed, row.small / 2 + row.bulk);
        assert_eq!(
            row.metadata_base,
            128 * (row.small + row.bulk)
                + 32 * row.committed
                + if row.private { 32 * row.small } else { 0 }
        );
        assert_eq!(
            row.locator,
            if detached {
                row.locator_bytes * row.committed
            } else {
                0
            }
        );
        assert_eq!(row.metadata_per_frame, row.metadata_base + row.locator);
        assert_eq!(
            row.m_bytes,
            row.metadata_per_frame * (row.d_bytes / USEFUL_PER_FRAME)
        );
        assert_eq!(
            row.g_bps,
            USEFUL_BPS + FRAMES_PER_SEC * row.metadata_per_frame
        );
        let (zn, zd) = row.layout.zone_fraction();
        let (rn, rd) = row.layout.repair_read_fraction(row.helpers);
        if detached {
            assert!(row.locator_bytes == 0 || row.locator_bytes == LOCATOR_BYTES);
            assert_eq!(row.cold_zone, ceil_mul_div(row.cold_bytes, zn, zd));
            assert!(row.cold_zone * zd >= row.cold_bytes * zn);
            assert!((row.cold_zone - 1) * zd < row.cold_bytes * zn);
            assert_eq!(row.cold_repair_read, ceil_mul_div(row.cold_bytes, rn, rd));
            assert!(row.cold_repair_read * rd >= row.cold_bytes * rn);
            assert!((row.cold_repair_read - 1) * rd < row.cold_bytes * rn);
            assert_eq!(row.archive_read_bps, USEFUL_BPS);
            assert_eq!(
                row.archive_write_per_zone_bps,
                ceil_mul_div(USEFUL_BPS, zn, zd)
            );
            assert_eq!(row.cold_storage, COLD_ZONES * row.cold_zone);
            assert_eq!(
                row.cold_helper,
                ceil_div(row.cold_repair_read, u128::from(row.helpers))
            );
        } else {
            assert_eq!(row.helpers, 0);
            assert_eq!(row.locator_bytes, 0);
            assert_eq!(row.cold_zone, 0);
            assert_eq!(row.cold_repair_read, 0);
            assert_eq!(row.archive_read_bps, 0);
            assert_eq!(row.archive_write_bps, 0);
            assert_eq!(row.cold_storage, 0);
            assert_eq!(row.cold_helper, 0);
        }
        assert_eq!(row.home_storage, HOT_COPIES * row.home_bytes);
        assert_eq!(row.stored_total, row.home_storage + row.cold_storage);
        assert_eq!(
            row.audit_bps,
            ceil_div(row.stored_total, plans.audit_seconds)
        );
        assert_eq!(
            row.live_read_bps,
            QUERY_READ_BPS
                + LIVE_FIRST_PER_FRAME * (row.small + row.bulk)
                + 6 * row.g_bps
                + ceil_div(row.d_bytes + row.m_bytes, RELOC_DIVISOR)
        );
        assert_eq!(
            row.live_write_bps,
            4 * row.g_bps
                + ceil_div(row.d_bytes + row.m_bytes, RELOC_DIVISOR)
                + 200 * (row.small * DISCARD_PER_SMALL)
        );
        assert_eq!(row.home_helper, ceil_div(row.home_bytes, HOME_HELPERS));
        assert_eq!(
            row.source_link_bps,
            ceil_div(row.home_helper, plans.repair_seconds)
                + ceil_div(row.cold_helper, plans.repair_seconds)
        );
        assert_eq!(row.source_link_cap_bps, 800_000_000 * row.pb);
        assert_eq!(row.shared_cap_bps, 4_000_000_000 * row.pb);
        let home_link = row.home_helper.div_ceil(plans.repair_seconds);
        let cold_link = row.cold_helper.div_ceil(plans.repair_seconds);
        assert_eq!(row.independent_link_bps, home_link.max(cold_link));
        assert!(row.peak_source_read_bps >= row.independent_link_bps);
        assert_eq!(
            row.independent_endpoints_pass,
            row.peak_source_read_bps <= 1_280_000_000 * row.pb
                && row.peak_ingress_bps <= 1_800_000_000 * row.pb
                && row.peak_target_write_bps <= 1_920_000_000 * row.pb
        );
        assert_eq!(
            row.restore_incoming_bytes,
            row.home_bytes + row.cold_repair_read
        );
        assert_eq!(row.restore_target_bytes, row.home_bytes + row.cold_zone);
        assert_eq!(
            row.restore_incoming_bps,
            row.home_bytes.div_ceil(plans.repair_seconds)
                + row.cold_repair_read.div_ceil(plans.repair_seconds)
        );
        assert_eq!(
            row.restore_target_bps,
            row.home_bytes.div_ceil(plans.repair_seconds)
                + row.cold_zone.div_ceil(plans.repair_seconds)
        );
        assert_eq!(
            row.restore_total_bps,
            row.restore_incoming_bps + row.restore_target_bps
        );
        assert_eq!(row.urgent_floor_bps, 500_000_000);
        assert_eq!(
            row.urgent_topup_bps,
            row.urgent_floor_bps.saturating_sub(row.first_unit_bps)
        );
        let first = if detached {
            row.cold_zone
        } else {
            row.home_bytes
        };
        assert!(first >= plans.unit_bytes);
        assert_eq!(row.first_unit_bps, first.div_ceil(plans.repair_seconds));
        if row.urgent_topup_bps > 0 {
            checks.urgent_topup_rows += 1;
        }
        assert_eq!(row.target_readback_bps, row.restore_target_bps);
        assert_eq!(
            row.shared_read_bps,
            row.live_read_bps + row.archive_read_bps + row.audit_bps + row.restore_incoming_bps
        );
        assert_eq!(
            row.shared_write_bps,
            row.live_write_bps + row.archive_write_bps + row.restore_target_bps
        );
        assert_eq!(
            row.shared_without_readback_bps,
            row.shared_read_bps + row.shared_write_bps + row.urgent_topup_bps
        );
        assert_eq!(
            row.shared_with_readback_bps,
            row.shared_without_readback_bps + row.target_readback_bps
        );
        assert_eq!(
            row.shared_without_pass,
            row.shared_without_readback_bps <= row.shared_cap_bps
        );
        assert_eq!(
            row.shared_with_pass,
            row.shared_with_readback_bps <= row.shared_cap_bps
        );
        assert_eq!(
            row.source_link_pass,
            row.source_link_bps <= row.source_link_cap_bps
        );
    }
    checks
}
