use super::super::super::pricing::arithmetic::{Res, add, field, fraction, mul, rate, scale};
use super::{case, prior, report};
use serde_json::{Value, json};

pub(in crate::bench_domains::renew::cells) fn packed(
    original: &Value,
    arms: &[Value],
    width: usize,
    allocation: u64,
    files: u64,
    seal: u64,
    reads: u64,
) -> Res<Value> {
    let mut v = prior::load(original)?;
    let p = &original["pricing"];
    let n = field(original.pointer("/probe/layout/extents"), "extent count")?;
    let bytes = address_rows(n)?;
    let row = bytes / n;
    let keys = mul(n + 1, 8, "address keys")?;
    let retained = add(&[100, keys, bytes], "container metadata")?;
    let visits = field(
        original.pointer("/probe/probe/point_io/checks"),
        "point tasks",
    )?;
    let point_rate = field(p.pointer("/budget/point_payload_bps"), "point budget")?;
    let extra = mul(visits, row, "sparse addresses")?;
    let payload = field(p.pointer("/point/total_bytes"), "point pass")?;
    v.point = scale(
        add(&[payload, extra], "packed points")?,
        point_rate,
        v.logical,
        "point traffic",
    )?;
    let rate_at_growth = scale(retained, v.growth, v.logical, "address enrollment")?;
    v.enrollment = add(&[v.enrollment, rate_at_growth], "total enrollment")?;
    v.retained_total = add(&[v.retained_total, retained], "retained map")?;
    let source_open = field(p.pointer("/charges/bind_bytes"), "source opening")?;
    v.cold_open = add(&[v.cold_open, 33, 100, 2 * row], "packed opening")?;
    v.route = add(&[v.route, bytes], "route and address walks")?;
    let walk = add(&[v.route, v.witness], "packed walk")?;
    let handback = add(
        &[
            mul(2, v.group_bytes, "handback body")?,
            v.catalog,
            v.cold_open,
            walk,
        ],
        "packed handback",
    )?;
    v.handback = rate(
        handback,
        v.history,
        v.logical,
        v.audit_seconds - v.repair_seconds,
    )?;
    let lanes = width as u64;
    let bills = case::price(&v, lanes, arms)?;
    let mut out = report::render(&v, lanes, 4 * lanes, allocation, files, &bills)?;
    let record = field(
        p.pointer("/evidence/arm/record_walk_bytes"),
        "source proofs",
    )?;
    let split = add(
        &[
            field(out.pointer("/split/sample_bytes"), "packed source")?,
            source_open,
            100,
            record,
            mul(2, seal, "container seal")?,
        ],
        "split with proofs, seal and source bind",
    )?;
    let conversion = scale(split, v.growth, v.logical, "packing rate")?;
    let one = add(&[v.group_bytes, v.catalog, walk], "quiet group")?;
    let quiet = mul(4, one, "two clean groups on two passes")?;
    let survey = mul(
        2,
        add(
            &[
                field(p.pointer("/charges/sweep_overhead_bytes"), "survey census")?,
                field(p.pointer("/interrupt/first_route_bytes"), "survey route")?,
                field(
                    p.pointer("/interrupt/first_witness_bytes"),
                    "survey witness",
                )?,
                row,
            ],
            "survey",
        )?,
        "two surveys",
    )?;
    let detached = add(
        &[v.movement, v.scan, v.point, v.audit_replay, v.enrollment],
        "continuous work",
    )?;
    let shared = fraction(v.shared_budget, 6, 5, "shared reserve")?;
    let slow = fraction(v.link_budget, 3, 10, "slow path")?;
    let service = |class: &Value| -> Res<Value> {
        if class.is_null() {
            return Ok(Value::Null);
        }
        let base = field(class.pointer("/worst/sample_bytes"), "worst replacement")?;
        let link = field(class.get("link_bps"), "helper link")?;
        let demand = |now: u64, later: u64| -> Res<u64> {
            let replacing = rate(
                add(&[base, now], "recovery")?,
                v.history,
                v.logical,
                v.repair_seconds,
            )?;
            let returning = rate(
                add(&[handback, later], "outstanding work")?,
                v.history,
                v.logical,
                v.audit_seconds - v.repair_seconds,
            )?;
            add(&[detached, replacing.max(returning)], "shared traffic")
        };
        let priority = demand(survey, quiet)?;
        let blind = demand(quiet, 0)?;
        let combined = add(&[priority, conversion], "conversion during growth")?;
        Ok(
            json!({"priority_bps":priority,"blind_bps":blind,"with_split_bps":combined,
            "fits_priority":priority<=shared&&link<=slow,"fits_blind":blind<=shared&&link<=slow,
            "fits_split":combined<=shared&&link<=slow}),
        )
    };
    out["container"] = json!({"address_bytes":bytes,"address_retained_bytes":retained,
        "point_address_bytes":extra,"point_read_calls_per_s":scale(reads,point_rate,v.logical,"point reads")?,
        "projected_files":scale(files,v.history,v.logical,"file projection")?,
        "projected_allocated_bytes":scale(allocation,v.history,v.logical,"space projection")?,
        "bind_bytes":v.cold_open,"handback_bytes":handback,
        "split_bytes_including_proofs":split,"split_at_growth_bps":conversion,"survey_bytes":survey,
        "quiet_bytes":quiet,"single":service(&out["single"])?,"pair":service(&out["pair"])?,
        "group":service(&out["group"])?,"assumptions":"one lookup per span, including anchors; zero page padding, no credit for cache hits; projected files and allocation assume unchanged sample density"});
    Ok(out)
}

fn address_rows(n: u64) -> Res<u64> {
    if !(1..=4096).contains(&n) {
        return Err(qoredb_goals::GoalError::Invalid(
            "invalid pack census".into(),
        ));
    }
    mul(
        n,
        120 + 32 * u64::from(n.next_power_of_two().ilog2()),
        "address bytes",
    )
}

#[test]
fn charge_the_entire_path_even_when_an_odd_level_is_padded() {
    assert_eq!(address_rows(1).unwrap(), 120);
    assert_eq!(address_rows(3).unwrap(), 552);
    assert_eq!(address_rows(64).unwrap(), 19_968);
    assert!(address_rows(0).is_err());
    assert!(address_rows(u64::MAX).is_err());
}
