//! Synthetic theoretical necessary service screen for Triad cold layouts.
//! No old timing replay, hardware measurement, qualification or deployment claim.

#[path = "triad_cost/checks.rs"]
mod checks;
#[path = "triad_cost/horizon.rs"]
mod horizon;
#[path = "triad_cost/model.rs"]
mod model;
#[path = "triad_cost/plans.rs"]
mod plans;
#[path = "triad_cost/report.rs"]
mod report;

const MIX_PLAN_BYTES: &[u8] = include_bytes!("../../../docs/research/mix-plan.json");
const REPAIR_PLAN_BYTES: &[u8] = include_bytes!("../../../docs/research/repair-plan.json");

#[test]
fn deterministic_triad_cost_report() {
    let frozen = plans::verify_plans(MIX_PLAN_BYTES, REPAIR_PLAN_BYTES);
    let rows = model::build_rows(&frozen);
    let check = checks::crosscheck(&frozen, &rows);
    let protocol_sha = qoredb_goals::canonical::sha256_hex(include_bytes!(
        "../../../docs/research/triad-protocol.md"
    ));
    let mix_sha = qoredb_goals::canonical::sha256_hex(MIX_PLAN_BYTES);
    let repair_sha = qoredb_goals::canonical::sha256_hex(REPAIR_PLAN_BYTES);
    let value = report::build(&frozen, &rows, &check, &protocol_sha, &mix_sha, &repair_sha);
    assert_eq!(value["schema"].as_str(), Some("qoredb-goals/triad-cost/v1"));
    assert_eq!(
        value["protocol_sha256"].as_str(),
        Some(protocol_sha.as_str())
    );
    assert_eq!(value["protocol_sha256"].as_str().map(str::len), Some(64));
    assert_eq!(value["synthetic"], true);
    assert_eq!(value["qualification_evidence"], false);
    assert_eq!(value["promotion"], false);
    assert_eq!(value["deployment_authorized"], false);
    assert_eq!(value["hardware_timing"], false);
    assert_eq!(value["rows"].as_u64(), Some(156));
    assert_eq!(value["crosscheck"]["mismatches"], 0);
    assert_eq!(value["crosscheck"]["rows"].as_u64(), Some(156));
    assert_eq!(value["screens"]["joint_fit_claimed"], false);
    assert_eq!(value["screens"]["aggregate"]["readback_pool_misses"], 156);
    assert_eq!(value["screens"]["aggregate"]["pool_misses"], 129);
    assert_eq!(value["screens"]["aggregate"]["independent_link_misses"], 36);
    assert_eq!(value["params"]["reserve_percent"], 20);
    assert_eq!(
        value["params"]["usable_shared_bps_per_pb"],
        4_000_000_000u64
    );
    assert_eq!(value["params"]["usable_link_bps_per_pb"], 800_000_000u64);
    assert_eq!(value["bounds"]["2PB"]["rows"], 78);
    assert_eq!(value["bounds"]["10PB"]["rows"], 78);
    let counts = value["layout_helper_counts"].as_object().expect("counts");
    assert_eq!(
        counts
            .values()
            .map(|v| v.as_u64().expect("count"))
            .sum::<u64>(),
        156
    );
    let line = serde_json::to_string(&value).expect("compact triad cost report");
    println!("\nQOREDB_TRIAD_COST {line}");
}

#[test]
fn arithmetic_and_layout_edges() {
    let frozen = plans::verify_plans(MIX_PLAN_BYTES, REPAIR_PLAN_BYTES);
    let rows = model::build_rows(&frozen);
    assert_eq!(rows.len(), 156);
    assert_eq!(rows.iter().filter(|r| r.helpers == 0).count(), 12);
    assert_eq!(rows.iter().filter(|r| r.helpers == 3).count(), 72);
    assert_eq!(rows.iter().filter(|r| r.helpers == 2).count(), 72);
    assert_eq!(rows.iter().filter(|r| r.locator_bytes == 48).count(), 72);
    assert_eq!(rows.iter().filter(|r| r.locator_bytes == 0).count(), 84);
    let control = rows
        .iter()
        .find(|r| r.pb == 2 && r.profile == "200+9/shared" && r.layout == plans::Layout::Control)
        .expect("control row");
    assert_eq!(control.helpers, 0);
    assert_eq!(control.metadata_per_frame, 30_240);
    assert_eq!(control.m_bytes, 60_480_000_000_000);
    assert_eq!(control.g_bps, 103_024_000);
    let relocation = plans::ceil_div(2_060_480_000_000_000, 86_400_000);
    assert_eq!(
        control.live_read_bps,
        200_000_000 + 6_400 * 209 + 6 * 103_024_000 + relocation
    );
    assert_eq!(
        control.live_write_bps,
        4 * 103_024_000 + relocation + 200 * (200 * 250)
    );
    assert_eq!(control.home_bytes, 2_060_480_000_000_000);
    assert_eq!(
        control.source_link_bps,
        plans::ceil_div(
            plans::ceil_div(2_060_480_000_000_000, 2),
            frozen.repair_seconds
        )
    );
    assert_eq!(control.urgent_topup_bps, 0);
    let triad = rows
        .iter()
        .find(|r| {
            r.pb == 10
                && r.profile == "1800+1/private"
                && r.layout == plans::Layout::Triad
                && r.helpers == 2
                && r.locator_bytes == 48
        })
        .expect("triad paid-locator row");
    assert_eq!(triad.metadata_base, 316_960);
    assert_eq!(triad.locator, 43_248);
    assert_eq!(triad.metadata_per_frame, 360_208);
    let triad_free = rows
        .iter()
        .find(|r| {
            r.pb == 10
                && r.profile == "1800+1/private"
                && r.layout == plans::Layout::Triad
                && r.helpers == 2
                && r.locator_bytes == 0
        })
        .expect("triad free-locator row");
    assert_eq!(triad_free.locator, 0);
    assert_eq!(triad_free.metadata_per_frame, 316_960);
    assert_eq!(
        triad.cold_zone,
        plans::ceil_mul_div(triad.cold_bytes, 7, 12)
    );
    assert_eq!(
        triad.cold_repair_read,
        plans::ceil_mul_div(triad.cold_bytes, 11, 12)
    );
    assert_eq!(
        triad.archive_write_per_zone_bps,
        plans::ceil_mul_div(100_000_000, 7, 12)
    );
    assert_eq!(
        triad.archive_write_bps,
        4 * triad.archive_write_per_zone_bps
    );
    assert_eq!(
        triad.cold_helper,
        plans::ceil_div(triad.cold_repair_read, 2)
    );
    assert_eq!(
        triad.source_link_bps,
        plans::ceil_div(triad.home_helper, frozen.repair_seconds)
            + plans::ceil_div(triad.cold_helper, frozen.repair_seconds)
    );
    assert_eq!(triad.urgent_topup_bps, 0);
    let edge2 = rows
        .iter()
        .find(|r| r.layout == plans::Layout::Edge && r.helpers == 2)
        .expect("edge two-helper row");
    assert_eq!(edge2.cold_repair_read, edge2.cold_bytes);
    assert_eq!(edge2.cold_zone, plans::ceil_mul_div(edge2.cold_bytes, 3, 5));
    assert_eq!(
        plans::Layout::Three.repair_read_fraction(2),
        plans::Layout::Three.repair_read_fraction(3)
    );
    assert_eq!(plans::Layout::Three.repair_read_fraction(2), (3, 4));
    assert_eq!(plans::Layout::Triad.repair_read_fraction(3), (3, 4));
    assert_eq!(plans::Layout::Triad.repair_read_fraction(2), (11, 12));
}
