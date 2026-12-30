//! Price-screen assertions for the clock-page report.

use super::ledger::Params;
use super::price::build;

pub fn validate(params: &Params) -> PriceStats {
    assert_eq!(params.sizes_pb, vec![2, 10]);
    assert_eq!(params.unit_bytes, 450_000_000_000);
    assert_eq!(params.unit_seconds, 900);
    assert_eq!(params.search_qps, 100);
    let value = build(params);
    let storage = value["storage_and_reads"].as_array().expect("storage rows");
    assert_eq!(storage.len(), 10);
    for row in storage {
        let direct = row["direct_read_bps"].as_u64().unwrap();
        let nav_sectors = row["direct_nav_sectors_per_lookup"].as_u64().unwrap();
        assert_eq!(direct, 200_000 * 512 * nav_sectors);
        assert_eq!(row["degraded_retry_bps"].as_u64().unwrap(), direct * 2);
        assert!(row["degraded_fallback_extra_bps"].as_u64().unwrap() > 0);
        assert!(row["nav_aux_one_copy_bytes"].as_u64().unwrap() > 0);
        assert!(row["resident_clock_one_copy"].as_u64().unwrap() > 0);
        assert!(row["selector_bytes_one_copy"].as_u64().unwrap() > 0);
        assert!(row["audit_bps"].as_u64().unwrap() > 0);
    }
    let rows = value["named_loss_classes"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let two = &rows[0];
    let ten = &rows[1];
    assert_eq!(two["pb"], 2);
    assert_eq!(ten["pb"], 10);
    assert_eq!(two["p"], 15);
    assert_eq!(two["r"], 16);
    assert_eq!(two["direct_extra_read_bps"], 102_400_000);
    assert_eq!(two["direct_peak_bps"], 7_997_220_443u64);
    assert_eq!(two["direct_residual_bps"], 2_779_557);
    assert_eq!(two["direct_fit_full"], true);
    assert_eq!(two["audit_bps"], 14_767_205);
    assert_eq!(two["audit_only_fit_full"], false);
    assert!(two["audit_only_residual_bps"].as_i64().unwrap() < 0);
    assert!(two["audit_only_residual_bps"].as_i64().unwrap() < -11_000_000);
    assert!(two["audit_bps"].as_u64().unwrap() > 2_779_557);
    assert_eq!(two["stress_fit_full"], false);
    assert_eq!(two["stress_residual_bps"], -201_851_707);
    assert_eq!(two["audit_only_assumes_all_200k_degraded"], false);
    assert_eq!(two["direct_max_degraded_retry_lookups_per_s"], 5_428);
    assert_eq!(two["direct_assumes_all_200k_degraded"], false);
    assert!(two["classes"].as_array().unwrap().len() == 5);
    assert_eq!(ten["direct_fit_full"], true);
    assert_eq!(ten["audit_only_fit_full"], true);
    assert_eq!(ten["stress_fit_full"], true);
    let screens = value["placement_screens"].as_array().unwrap();
    assert_eq!(screens.len(), 8);
    let two_cyclic = screens
        .iter()
        .find(|row| row["pb"] == 2 && row["body"] == "cyclic" && row["range"] == 3)
        .unwrap();
    assert_eq!(two_cyclic["direct_only"]["full_fit_count"], 5);
    assert_eq!(two_cyclic["audit_only"]["full_fit"], false);
    assert_eq!(two_cyclic["audit_only"]["full_fit_count"], 0);
    assert!(
        two_cyclic["audit_only"]["full_residual_bps"]
            .as_i64()
            .unwrap()
            < 0
    );
    assert_eq!(two_cyclic["stress_install_repair"]["full_fit_count"], 0);
    assert_eq!(two_cyclic["stress_install_repair"]["full_fit"], false);
    let deep = value["deep_fallback"].as_array().unwrap();
    assert_eq!(deep.len(), 2);
    assert_eq!(deep[0]["pb"], 2);
    assert_eq!(deep[0]["audit_only_placement"]["full_fit"], false);
    assert_eq!(deep[0]["audit_only_placement"]["full_fit_count"], 0);
    let urgent = value["urgent_450gb"].as_array().unwrap();
    assert_eq!(urgent.len(), 2);
    assert_eq!(urgent[0]["cold_at_full_bps"], 665_978_802u64);
    assert_eq!(urgent[0]["cold_sufficient"], true);
    assert_eq!(urgent[0]["home_sufficient"], false);
    assert_eq!(urgent[0]["home_topup_if_assigned_bps"], 480_568_458u64);
    assert_eq!(urgent[1]["cold_at_full_bps"], 3_341_452_053u64);
    assert_eq!(urgent[1]["cold_sufficient"], true);
    PriceStats {
        storage_rows: 10,
        named_rows: 2,
        placement_screens: 8,
        urgent_rows: 2,
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PriceStats {
    pub storage_rows: u64,
    pub named_rows: u64,
    pub placement_screens: u64,
    pub urgent_rows: u64,
}
