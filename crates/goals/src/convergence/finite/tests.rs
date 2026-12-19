use super::*;

pub(super) fn menu() -> Prices {
    Prices {
        schema: "qoredb-goals/finite-plan/v1".into(),
        qualification_evidence: false,
        protocol_sha256: sha256_hex(PROTOCOL),
        inputs_sha256: sha256_hex(b"records"),
        convergence_sha256: "0".repeat(64),
        links_gbps: vec![10, 40, 100],
        lanes: vec![1, 4, 11],
        max_owners_per_2pb: 4,
        max_capacity_pct: 200,
        client_turn_ns: 16000,
        read_ns: 1000,
        probe_device_ns: 32000,
    }
}

#[test]
fn malformed_price_menus_cannot_bypass_controls_or_change_scope() {
    let bytes = serde_json::to_vec(&menu()).unwrap();
    assert!(Prices::parse(&bytes, b"records").is_ok());
    assert!(Prices::parse(&bytes, b"substitute").is_err());
    for (field, v) in [
        ("schema", json!("other")),
        ("qualification_evidence", json!(true)),
        ("protocol_sha256", json!("0".repeat(64))),
        ("links_gbps", json!([25, 100])),
        ("links_gbps", json!([10, 10])),
        ("lanes", json!([])),
        ("lanes", json!([4, 8])),
        ("max_capacity_pct", json!(401)),
        ("max_owners_per_2pb", json!(u64::MAX)),
        ("client_turn_ns", json!(0)),
        ("read_ns", json!(0)),
        ("probe_device_ns", json!(0)),
        ("approved", json!(true)),
    ] {
        let mut bad = json!(menu());
        bad[field] = v;
        assert!(
            Prices::parse(&serde_json::to_vec(&bad).unwrap(), b"records").is_err(),
            "{field}"
        );
    }
}

#[test]
fn cached_quotes_preserve_original_rates_across_station_counts() {
    let (p, base, ds) = Plan::parse(PREVIOUS, SOURCES).unwrap();
    let d = ds
        .into_iter()
        .find(|d| d.id() == "indexed-array8-run-borrow-8-unit-foreground")
        .unwrap();
    let s = p.scenarios.iter().find(|s| s.id == "dispersed").unwrap();
    let book = simulation::Market::new(&base, s, d);
    let m = book.price(&p, 4, 11).unwrap();
    let old = simulation::Model::build(&p, &base, s, d).unwrap();
    assert_eq!(old.run(0, true).unwrap(), m.run(0, true).unwrap());
    assert_eq!(m.ordered_ns_per_s, 699_955_574);
    let one = book.price(&p, 1, 1).unwrap();
    assert_eq!(one.cost_pool_bytes, m.cost_pool_bytes);
    assert!(one.private_slots_bytes < m.private_slots_bytes);
    assert_ne!(one.run(0, false).unwrap().failed & 16, 0);
}
