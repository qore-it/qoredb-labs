//! Synthetic structural cost comparison for anchor placement.
//! No timing, service, promotion or deployment claim.

#[path = "anchor_cost/checks.rs"]
mod checks;
#[path = "anchor_cost/model.rs"]
mod model;
#[path = "anchor_cost/report.rs"]
mod report;

const PROTOCOL_BYTES: &[u8] = include_bytes!("../../../docs/research/anchor-rank-protocol.md");

#[test]
fn deterministic_anchor_cost_report() {
    let value = report::build(PROTOCOL_BYTES);
    assert_eq!(value["synthetic"], true);
    assert_eq!(value["deployment_authorized"], false);
    assert_eq!(value["promotion"], false);
    assert_eq!(value["qualification_evidence"], false);
    assert_eq!(value["hardware_timing"], false);
    assert_eq!(value["full_fit_claimed"], false);
    assert_eq!(
        value["schema"].as_str(),
        Some("qoredb-goals/anchor-cost/v1")
    );
    assert_eq!(value["protocol_sha256"].as_str().map(str::len), Some(64));
    assert_eq!(value["shapes"].as_array().expect("shapes").len(), 30);
    assert_eq!(
        value["workloads_2pb"].as_array().expect("workloads").len(),
        60
    );
    assert_eq!(
        value["startup"]["optimistic_one_atomic_scatter"]["fits_startup_only"],
        true
    );
    assert_eq!(
        value["reads"]["exceeds_original_cpu_without_byte_service"],
        true
    );
    assert_eq!(value["owner_only_tail_links"]["walk_steps"], 4_096);
    let line = serde_json::to_string(&value).expect("compact anchor cost report");
    println!("\nQOREDB_ANCHOR_COST {line}");
}

#[test]
fn adjacent_and_negative_checks() {
    checks::verify_edges();
    let n256 = 1u128 << 8;
    assert_eq!(model::direct_head_table_ceiling(n256), 122_880);
    let clustered = model::cow_path(8, 8, model::Pattern::Clustered);
    let dispersed = model::cow_path(8, 8, model::Pattern::Dispersed);
    assert_eq!(clustered.internal_nodes, 12);
    assert_eq!(dispersed.internal_nodes, 47);
    assert!(clustered.path_bytes < dispersed.path_bytes);
    assert!(model::startup_unbatched(2).fits_startup_only);
    assert!(!model::startup_unbatched(3).fits_startup_only);
    assert!(!model::startup_unbatched(8).fits_startup_only);
    assert!(!model::startup_unbatched(40).fits_startup_only);
    let read = model::read_geometry();
    assert_eq!(read.bytes_with_page, 4_696);
    assert_eq!(2 * model::CONTACT_CPU_NS, 4_000);
    assert_eq!(model::owner_marker_walk_bytes(), 32_768);
    assert_eq!(
        model::owner_marker_walk_bytes() / model::OWNER_LINK_BYTES,
        4_096
    );
}
