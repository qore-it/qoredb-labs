use super::{checks::Checks, model::Row, plans::*};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn summary(rows: &[&Row]) -> Value {
    let min = rows
        .iter()
        .min_by_key(|r| r.shared_without_readback_bps)
        .unwrap();
    let max = rows
        .iter()
        .max_by_key(|r| r.shared_without_readback_bps)
        .unwrap();
    let with = rows
        .iter()
        .map(|r| r.shared_with_readback_bps)
        .min()
        .unwrap();
    let count = |f: fn(&Row) -> bool| rows.iter().filter(|r| f(r)).count();
    json!({
        "rows":rows.len(),"least":min.key(),"greatest":max.key(),
        "min_bps":num(min.shared_without_readback_bps),"max_bps":num(max.shared_without_readback_bps),
        "min_with_readback_bps":num(with),
        "pool_misses":count(|r|!r.shared_without_pass),
        "readback_pool_misses":count(|r|!r.shared_with_pass),
        "independent_link_misses":count(|r|r.independent_link_bps>r.source_link_cap_bps),
        "co_routed_link_misses":count(|r|!r.source_link_pass),
        "independent_endpoint_misses":count(|r|!r.independent_endpoints_pass),
        "without_readback_including_endpoints":count(|r|r.shared_without_pass && r.independent_link_bps<=r.source_link_cap_bps && r.independent_endpoints_pass),
        "extra_stream_pool_misses":count(|r|r.shared_without_readback_bps+EXTRA_READ_BPS>r.shared_cap_bps),
        "without_readback_both_limits":count(|r|r.shared_without_pass && r.independent_link_bps<=r.source_link_cap_bps),
        "with_readback_both_limits":count(|r|r.shared_with_pass && r.independent_link_bps<=r.source_link_cap_bps),
    })
}

pub fn build(
    plans: &Plans,
    rows: &[Row],
    checks: &Checks,
    protocol: &str,
    mix: &str,
    repair: &str,
) -> Value {
    let mut counts = BTreeMap::new();
    let mut groups: BTreeMap<String, Vec<&Row>> = BTreeMap::new();
    let mut bounds = BTreeMap::new();
    for row in rows {
        let id = format!("{:?}:{}:L{}", row.layout, row.helpers, row.locator_bytes);
        *counts.entry(id.clone()).or_insert(0usize) += 1;
        groups
            .entry(format!("{}PB:{id}", row.pb))
            .or_default()
            .push(row);
    }
    for &pb in &plans.sizes_pb {
        let group = rows.iter().filter(|r| r.pb == pb).collect::<Vec<_>>();
        bounds.insert(format!("{pb}PB"), summary(&group));
    }
    let detail: BTreeMap<_, _> = groups.iter().map(|(k, rs)| (k, summary(rs))).collect();
    let aggregate = summary(&rows.iter().collect::<Vec<_>>());
    let ids = rows
        .iter()
        .map(Row::key)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(ids.len(), rows.len());
    assert_eq!(checks.urgent_topup_rows, 0);
    json!({
        "schema":"qoredb-goals/triad-cost/v1","protocol_sha256":protocol,
        "mix_plan_sha256":mix,"repair_plan_sha256":repair,
        "synthetic":true,"qualification_evidence":false,"hardware_timing":false,
        "promotion":false,"deployment_authorized":false,
        "params":{
            "reserve_percent":plans.reserve_percent,"shared_bps_per_pb":plans.shared_bps_per_pb,
            "link_bps_per_pb":plans.link_bps_per_pb,"usable_shared_bps_per_pb":plans.usable(plans.shared_bps_per_pb),
            "usable_link_bps_per_pb":plans.usable(plans.link_bps_per_pb),
            "usable_source_bps_per_pb":plans.usable(plans.source_bps_per_pb),
            "usable_ingress_bps_per_pb":plans.usable(plans.ingress_bps_per_pb),
            "usable_target_bps_per_pb":plans.usable(plans.target_bps_per_pb),
            "hot_seconds":plans.hot_seconds,"repair_seconds":plans.repair_seconds,
            "audit_seconds":plans.audit_seconds,"urgent_floor_bps":plans.unit_bytes/plans.unit_seconds
        },
        "rows":rows.len(),"rows_sha256":sha256_hex(&serde_json::to_vec(rows).unwrap()),
        "crosscheck":{"rows":checks.rows,"mismatches":0},
        "screens":{"joint_fit_claimed":false,"aggregate":aggregate},
        "layout_helper_counts":counts,"by_layout":detail,"bounds":bounds,
        "lightest_mix":rows.iter().filter(|r|r.profile=="200+9/shared").collect::<Vec<_>>(),
        "scope":"Optimistic balanced sources, no replay or spare. Co-routed links sum both contributions; independent links take the larger. No audit overlap, no measured service."
    })
}
