use super::*;

fn fixture() -> Result<(Plan64, Plan, frontier_space::Plan, Design)> {
    let p: Plan64 = serde_json::from_slice(FROZEN)?;
    let (plan, b, mut designs) = base()?;
    designs.retain(|d| {
        d.placement == Placement::Array8
            && d.authority == Authority::Indexed
            && d.repair == Repair::Unit
            && d.serving == Serving::Scan
    });
    let design = need(
        designs
            .into_iter()
            .find(|d| d.priority == Priority::Foreground),
        "missing scan design",
    )?;
    Ok((p, plan, b, design))
}

#[test]
fn owner_demand_toggles_memory_and_outcome() {
    let (p, plan, b, design) = fixture().unwrap();
    let graph = traffic::Route::ALL[0].graph();
    let cards = plan
        .scenarios
        .iter()
        .map(|s| {
            b.price(
                frontier_space::Scenario {
                    small: s.small.into(),
                    pb: s.pb.into(),
                    private: true,
                    placement: frontier_space::Placement::Array8,
                    helper_pct: s.helper_pct.into(),
                },
                design.frontier(),
            )
            .card
        })
        .collect::<Vec<_>>();
    let bills = cards
        .iter()
        .map(|c| graph.traffic(c, &p).unwrap())
        .collect::<Vec<_>>();
    let services = ports::services(&p);
    let point = [p.max_capacity_pct, 1, 1];
    let base = Basis {
        p: &p,
        plan: &plan,
        b: &b,
        design,
        services: &services,
        order: 0,
        extra: 0,
    };
    let ctx = Context {
        base: &base,
        graph: &graph,
        traffic: &bills,
    };
    let plain = audit_point(&ctx, 0, point).unwrap();
    assert_eq!(plain.json["memory_fits"], json!(true));
    let extra = u64::try_from(b.resident_bytes + 1).unwrap();
    let over_base = Basis { extra, ..base };
    let over_ctx = Context {
        base: &over_base,
        graph: &graph,
        traffic: &bills,
    };
    let over_detail = audit_point(&over_ctx, 0, point).unwrap();
    assert_eq!(over_detail.json["memory_fits"], json!(false));
    let before = plain.json["worst_case_memory_bytes"].as_u64().unwrap();
    let after = over_detail.json["worst_case_memory_bytes"]
        .as_u64()
        .unwrap();
    assert_eq!(after - before, extra);
    let (_, mask, reason) = over_detail.first.unwrap();
    assert_ne!(mask & MASK_STOCK, 0);
    assert_eq!(reason, "stock");
}

#[test]
fn insufficient_order_port_or_fabric_is_rejected() {
    let p: Plan64 = serde_json::from_slice(FROZEN).unwrap();
    assert!(check_order(&p, PRIOR_ORDER).is_ok());
    assert!(check_order(&p, 444_470_339).is_ok());
    assert!(check_order(&p, 0).is_err());
    let slow = *p.links_gbps.iter().min().unwrap();
    assert!(check_order(&p, u64::try_from(bandwidth(slow) + 1).unwrap()).is_err());
    assert!(check_order(&p, u64::try_from(bandwidth(p.fabric_gbps) + 1).unwrap()).is_err());
    assert!(reprice(&json!({}), 444_470_339, 0).is_err());
}
