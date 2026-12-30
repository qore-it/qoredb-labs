//! Adaptive clock-page navigation, page model and loss-class pricing screen.

#![recursion_limit = "512"]

#[path = "page_colours/bound.rs"]
mod bound;
#[path = "clock_page/checks.rs"]
mod checks;
#[path = "clock_page/cuts.rs"]
mod cuts;
#[path = "clock_page/damage.rs"]
mod damage;
#[path = "clock_page/fixtures.rs"]
mod fixtures;
#[path = "clock_page/history.rs"]
mod history;
#[path = "clock_page/layout.rs"]
mod layout;
#[path = "folio_price/ledger.rs"]
mod ledger;
#[path = "clock_page/page.rs"]
mod page;
#[path = "clock_page/price.rs"]
mod price;
#[path = "clock_page/price_check.rs"]
mod price_check;
#[path = "clock_page/range.rs"]
mod range;
#[path = "clock_page/report.rs"]
mod report;

use qoredb_goals::canonical::sha256_hex;

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/clock-page-protocol.md");
const SECOND_GROWTH: &[u8] = include_bytes!("../../../docs/research/second-growth-protocol.md");
const PAGE_COLOURS: &[u8] = include_bytes!("../../../docs/research/page-colours-protocol.md");
const FOLIO: &[u8] = include_bytes!("../../../docs/research/folio-protocol.md");
const REPAIR_PLAN: &[u8] = include_bytes!("../../../docs/research/repair-plan.json");
const FRONTIER_PLAN: &[u8] = include_bytes!("../../../docs/research/frontier-plan.json");

const PROTOCOL_SHA: &str = "4bb06fc7fd67050f5b44a6e84927a2387fdb6214ae4d69aec970fb2e54a5fee4";
const SECOND_GROWTH_SHA: &str = "fa6a4e85561c25368f373f6b85acf607e7584d69619fe5c727bc6965b6e802d1";
const PAGE_COLOURS_SHA: &str = "273e2396d50f0290cb943720dd5771383898acd646492c9bc818217842ede9f5";
const FOLIO_SHA: &str = "2f93645f30d630e6bf4f052950fbe408a2a201fa8ceecf9f97627329ee447f32";

fn verify_pins() {
    assert_eq!(sha256_hex(PROTOCOL), PROTOCOL_SHA);
    assert_eq!(sha256_hex(SECOND_GROWTH), SECOND_GROWTH_SHA);
    assert_eq!(sha256_hex(PAGE_COLOURS), PAGE_COLOURS_SHA);
    assert_eq!(sha256_hex(FOLIO), FOLIO_SHA);
}

#[test]
fn deterministic_clock_page_report() {
    verify_pins();
    let params = ledger::Params::from_plans(REPAIR_PLAN, FRONTIER_PLAN);
    let value = report::build(
        PROTOCOL_SHA,
        SECOND_GROWTH_SHA,
        PAGE_COLOURS_SHA,
        FOLIO_SHA,
        &params,
    );
    assert_eq!(value["schema"], "qoredb-goals/clock-page/v1");
    assert_eq!(value["marker"], "QOREDB_CLOCK_PAGE");
    assert_eq!(value["protocol_sha256"], PROTOCOL_SHA);
    assert_eq!(value["second_growth_protocol_sha256"], SECOND_GROWTH_SHA);
    assert_eq!(value["page_colours_protocol_sha256"], PAGE_COLOURS_SHA);
    assert_eq!(value["folio_protocol_sha256"], FOLIO_SHA);
    assert_eq!(value["synthetic"], true);
    assert_eq!(value["hardware_timing"], false);
    assert_eq!(value["qualification_evidence"], false);
    assert_eq!(value["promotion"], false);
    assert_eq!(value["deployment_authorized"], false);

    let model = &value["model"];
    assert_eq!(model["page_bytes"], 512);
    assert_eq!(model["header_bytes"], 32);
    assert_eq!(model["nav_entry_bytes"], 16);
    assert_eq!(model["nav_capacity"], 30);
    assert_eq!(model["selector_entry_bytes"], 80);
    assert_eq!(model["selector_capacity"], 6);
    assert_eq!(model["first_nav_overflow_depth"], 31);
    assert_eq!(model["dense_first_nav_overflow_depth"], 61);
    let history = &model["history"];
    assert_eq!(history["cases"], 3);
    assert_eq!(history["immutable_parent_checks"], 1);
    assert!(history["lookup_pairs"].as_u64().unwrap() > 0);
    assert!(history["pins_inside_history"].as_u64().unwrap() > 0);
    assert!(history["old_fork_lookups"].as_u64().unwrap() > 0);
    assert!(history["deleted_winners"].as_u64().unwrap() > 0);
    assert!(history["tie_lookups"].as_u64().unwrap() > 0);
    assert!(history["late_tie_lookups"].as_u64().unwrap() > 0);
    assert!(history["multi_page_lookups"].as_u64().unwrap() > 0);
    assert!(history["missing_nav_checks"].as_u64().unwrap() > 0);
    assert!(history["corrupted_nav_checks"].as_u64().unwrap() > 0);
    assert!(history["stale_nav_checks"].as_u64().unwrap() > 0);
    assert!(history["missing_selector_checks"].as_u64().unwrap() > 0);
    assert!(history["corrupted_selector_checks"].as_u64().unwrap() > 0);
    assert!(history["stale_selector_checks"].as_u64().unwrap() > 0);
    assert!(history["denied_nav_checks"].as_u64().unwrap() > 0);
    assert!(history["denied_selector_checks"].as_u64().unwrap() > 0);
    assert!(history["revoked_checks"].as_u64().unwrap() > 0);
    assert!(history["false_negative_rejected"].as_u64().unwrap() > 0);
    assert!(history["incomplete_nav_checks"].as_u64().unwrap() > 0);
    assert!(history["resurrection_controls_rejected"].as_u64().unwrap() > 0);
    assert!(history["reopen_checks"].as_u64().unwrap() > 0);
    assert!(history["move_checks"].as_u64().unwrap() > 0);
    assert!(history["later_append_checks"].as_u64().unwrap() > 0);
    assert!(history["append_stale_checks"].as_u64().unwrap() > 0);
    assert!(history["range_checks"].as_u64().unwrap() > 0);
    assert!(history["range_gap_empty_checks"].as_u64().unwrap() > 0);
    assert!(history["range_refused_checks"].as_u64().unwrap() > 0);
    assert!(history["range_missing_checks"].as_u64().unwrap() > 0);
    assert!(history["range_corrupted_checks"].as_u64().unwrap() > 0);
    assert!(history["range_incomplete_checks"].as_u64().unwrap() > 0);

    let depths = value["layout"]["depths"].as_array().unwrap();
    assert_eq!(depths.len(), 10);
    let d24 = depths.iter().find(|row| row["depth"] == 24).unwrap();
    assert_eq!(d24["nav_pages"], 1);
    assert_eq!(d24["nav_header_bytes"], 32);
    assert_eq!(d24["nav_entry_bytes"], 384);
    assert_eq!(d24["nav_padding_bytes"], 96);
    assert_eq!(d24["nav_total_bytes"], 512);
    assert_eq!(d24["selector_pages"], 4);
    assert_eq!(d24["selector_header_bytes"], 128);
    assert_eq!(d24["selector_entry_bytes"], 1920);
    assert_eq!(d24["selector_padding_bytes"], 0);
    assert_eq!(d24["selector_total_bytes"], 2048);
    assert_eq!(d24["resident_clock_bytes"], 384);
    assert_eq!(d24["page_colours_floor_bits"], 41);
    assert_eq!(d24["sparse_recorded_pin_nav_reads"], 1);
    assert_eq!(d24["dense_recorded_pin_nav_reads"], 0);
    let d31 = depths.iter().find(|row| row["depth"] == 31).unwrap();
    assert_eq!(d31["nav_pages"], 2);
    assert_eq!(d31["fallback_status"], "bounded_multi");
    let d384 = depths.iter().find(|row| row["depth"] == 384).unwrap();
    assert_eq!(d384["nav_pages"], 13);
    assert_eq!(d384["fallback_nav_sectors"], 13);
    assert_eq!(d384["fallback_status"], "bounded_multi");
    assert_eq!(d384["page_colours_floor_bits"], 2140);
    let d1536 = depths.iter().find(|row| row["depth"] == 1536).unwrap();
    assert_eq!(d1536["nav_pages"], 52);
    assert_eq!(d1536["fallback_status"], "refused");
    assert_eq!(d1536["fallback_nav_sectors"], 1);

    let agg = value["layout"]["aggregates_901_f_versions"]
        .as_array()
        .unwrap();
    assert_eq!(agg.len(), 10);
    let agg24_2 = agg
        .iter()
        .find(|row| row["pb"] == 2 && row["depth"] == 24)
        .unwrap();
    assert_eq!(agg24_2["versions"], 1_794_215_360_000u64);
    assert_eq!(agg24_2["keys"], 74_758_973_333u64);
    assert_eq!(agg24_2["nav_total_one_copy"], 38_276_594_346_496u64);
    assert_eq!(agg24_2["nav_total_four_copies"], 153_106_377_385_984u64);
    assert_eq!(agg24_2["resident_clock_one_copy"], 28_707_445_759_872u64);
    assert_eq!(
        agg24_2["page_colours_floor_bits_one_copy"],
        3_065_117_906_653u64
    );
    assert_eq!(agg24_2["page_colours_floor_one_copy"], 383_139_738_332u64);
    assert_eq!(
        agg24_2["page_colours_floor_four_copies"],
        1_532_558_953_327u64
    );
    assert_eq!(agg24_2["page_colours_one_exceeds_resident"], false);
    assert_eq!(agg24_2["page_colours_four_exceeds_resident"], false);
    let agg24_10 = agg
        .iter()
        .find(|row| row["pb"] == 10 && row["depth"] == 24)
        .unwrap();
    assert_eq!(
        agg24_10["page_colours_floor_bits_one_copy"],
        15_378_784_573_306u64
    );
    assert_eq!(
        agg24_10["page_colours_floor_one_copy"],
        1_922_348_071_664u64
    );
    assert_eq!(agg24_10["page_colours_one_exceeds_resident"], false);
    assert_eq!(agg24_10["page_colours_four_exceeds_resident"], true);
    let agg31_10 = agg
        .iter()
        .find(|row| row["pb"] == 10 && row["depth"] == 31)
        .unwrap();
    assert_eq!(
        agg31_10["page_colours_floor_one_copy"],
        2_359_451_606_444u64
    );
    assert_eq!(agg31_10["page_colours_one_exceeds_resident"], true);

    let cuts = &value["cuts"];
    assert_eq!(cuts["stats"]["agreement"], true);
    assert_eq!(cuts["resident_vector_built_once"], true);
    assert_eq!(cuts["volume_vectors_built_once"], true);
    assert_eq!(cuts["rows"].as_array().unwrap().len(), 2);
    let cut24 = &cuts["rows"][0];
    assert_eq!(cut24["depth"], 24);
    assert_eq!(cut24["sector_agreement"], true);
    assert_eq!(cut24["resident_bytes_per_key"], 384);
    assert_eq!(cut24["volume_exact_bytes"], 448);
    assert_eq!(cut24["volume_sectors"], 2);
    assert_eq!(cut24["volume_sector_bytes"], 1024);
    assert!(
        cut24["partial_cut_total_sectors"].as_u64().unwrap()
            <= cut24["complete_cut_total_sectors"].as_u64().unwrap()
    );
    let cut384 = &cuts["rows"][1];
    assert_eq!(cut384["depth"], 384);
    assert_eq!(cut384["resident_bytes_per_key"], 6144);
    assert_eq!(cut384["volume_exact_bytes"], 6208);
    assert_eq!(cut384["volume_sectors"], 14);
    assert_eq!(cut384["volume_sector_bytes"], 7168);
    assert!(cut384["adaptive_max_sectors"].as_u64().unwrap() >= 13);

    let findings = &value["findings"];
    assert_eq!(findings["direct_extra_sector_bps"], 102_400_000);
    assert_eq!(findings["two_pb_split_direct_residual_bps"], 2_779_557);
    assert_eq!(findings["two_pb_split_direct_fits_full"], true);
    assert_eq!(findings["two_pb_split_audit_only_fits_full"], false);
    assert!(
        findings["two_pb_split_audit_only_residual_bps"]
            .as_i64()
            .unwrap()
            < 0
    );
    assert_eq!(findings["two_pb_split_stress_fits_full"], false);
    assert!(
        findings["two_pb_split_stress_residual_bps"]
            .as_i64()
            .unwrap()
            < 0
    );
    assert!(
        findings["two_pb_split_audit_lower_bound_bps"]
            .as_u64()
            .unwrap()
            > 2_779_557
    );
    assert_eq!(findings["two_pb_audit_only_best_shared"]["full_fit"], false);
    assert_eq!(
        findings["two_pb_audit_only_best_shared"]["full_fit_count"],
        0
    );
    assert_eq!(findings["two_pb_degraded_all_200k"], false);
    assert_eq!(findings["two_pb_audit_only_degraded_all_200k"], false);
    assert_eq!(
        findings["two_pb_audit_only_max_degraded_retry_lookups_per_s"],
        0
    );
    assert_eq!(findings["two_pb_deep_384_placement_fits"], false);
    assert_eq!(findings["ten_pb_split_direct_fits_full"], true);
    assert_eq!(findings["ten_pb_split_audit_only_fits_full"], true);
    assert_eq!(findings["ten_pb_split_stress_fits_full"], true);
    assert_eq!(
        value["price"]["named_loss_classes"][0]["direct_peak_bps"],
        7_997_220_443u64
    );
    assert_eq!(
        value["price"]["named_loss_classes"][0]["classes"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    assert!(
        value["price"]["named_loss_classes"][0]["classes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|class| class["direct_link_fit"].is_boolean()
                && class["audit_only_link_fit"].is_boolean()
                && class["stress_link_fit"].is_boolean())
    );
    assert_eq!(value["price"]["deep_fallback"].as_array().unwrap().len(), 2);
    assert_eq!(value["price"]["urgent_450gb"].as_array().unwrap().len(), 2);
    assert_eq!(
        value["price"]["storage_and_reads"]
            .as_array()
            .unwrap()
            .len(),
        10
    );
    assert_eq!(
        value["price"]["placement_screens"]
            .as_array()
            .unwrap()
            .len(),
        8
    );

    let line = serde_json::to_string(&value).expect("compact clock page report");
    println!("\nQOREDB_CLOCK_PAGE {line}");
}

#[test]
fn layout_boundaries_are_exact() {
    verify_pins();
    let stats = layout::validate();
    assert_eq!(stats.rows, 10);
    assert_eq!(stats.first_overflow, 31);
    assert_eq!(stats.dense_first_overflow, 61);
    assert_eq!(layout::depth_row(24).page_colours_floor_bits, 41);
    assert_eq!(layout::depth_row(384).page_colours_floor_bits, 2140);
    assert_eq!(
        layout::depth_row(384).page_colours_control_bits,
        384 * (64 + 6)
    );
    assert_eq!(bound::bits_per_key(24, 6), 41);
    assert_eq!(bound::bits_per_key(384, 6), 2140);
    let a = layout::aggregate(2, 24);
    assert!(a.nav_exceeds_resident);
    assert!(a.resident_exceeds_resident);
    assert_eq!(a.nav_total_one, 38_276_594_346_496);
    assert_eq!(a.page_colours_floor_bits_one, 3_065_117_906_653);
    assert_eq!(a.page_colours_floor_one, 383_139_738_332);
    assert!(!a.page_colours_one_exceeds_resident);
    assert!(!a.page_colours_four_exceeds_resident);
    let long = layout::aggregate(10, 24);
    assert_eq!(long.page_colours_floor_one, 1_922_348_071_664);
    assert!(!long.page_colours_one_exceeds_resident);
    assert!(long.page_colours_four_exceeds_resident);
    let b = layout::aggregate(10, 384);
    assert!(b.nav_total_one > a.nav_total_one);
    assert!(b.keys > 0);
    assert!(b.page_colours_one_exceeds_resident);
}

#[test]
fn loss_class_and_storage_checks() {
    verify_pins();
    let params = ledger::Params::from_plans(REPAIR_PLAN, FRONTIER_PLAN);
    let stats = price_check::validate(&params);
    assert_eq!(stats.storage_rows, 10);
    assert_eq!(stats.named_rows, 2);
    assert_eq!(stats.placement_screens, 8);
    assert_eq!(stats.urgent_rows, 2);
}
