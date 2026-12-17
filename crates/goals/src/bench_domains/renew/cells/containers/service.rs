//! Optimistic point-service alternatives with the original site outage intact.
use super::*;
use crate::bench_domains::renew::pricing::arithmetic::{add, mul, rate, scale, sub};

pub(super) fn assess(v: &Value, prior: &Value, pages: &Value) -> Result<Value> {
    let p = &v["pricing"];
    let budget = &p["budget"];
    let source = &prior["pricing"];
    let logical = number(&source["evidence"]["arm"], "logical_bytes")?;
    let payload = number(&source["budget"], "point_payload_bps")?;
    let bytes = mul(
        number(&v["probe"]["probe"], "points")?,
        number(pages, "page_bytes")?,
        "one page per query",
    )?;
    let point = &source["point"];
    let fixed = add(
        &[number(point, "proof_bytes")?, number(point, "visit_bytes")?],
        "point proofs and visits",
    )?;
    let serving = |data| {
        scale(
            add(&[fixed, data], "serving bytes")?,
            payload,
            logical,
            "serving rate",
        )
    };
    let separate = scale(bytes, payload, logical, "separate point service")?;
    let shared = number(budget, "usable_shared_150_bps")?;
    let original = number(&p["foreground"], "point_bps")?;
    let other = |class: &str| {
        sub(
            number(&p["container"][class], "with_split_bps")?,
            original,
            "shared service without point traffic",
        )
    };
    let single = other("single")?;
    let two_pages = number(pages, "ideal_two_page_bps")?;
    ensure(
        add(
            &[single, serving(mul(2, bytes, "two pages")?)?],
            "two-page rate",
        )? == two_pages,
        "point service does not reproduce the two-role control",
    )?;
    let provision = |n| scale(n, 5, 4, "20% reserve");
    let scenarios = |base: u64| -> Result<Value> {
        let combined = add(&[base, serving(bytes)?], "one-page shared rate")?;
        let detached = add(&[base, serving(0)?], "shared rate with separate data")?;
        Ok(json!({
            "one_page_shared_bps":combined,"one_page_shared_gap_bps":combined.saturating_sub(shared),
            "separate_shared_bps":detached,"separate_shared_gap_bps":detached.saturating_sub(shared),
            "one_page_provision_bps":provision(combined)?,"without_points_bps":base
        }))
    };

    let h = number(p, "group_bytes")?;
    ensure(
        p["group"]["lost_bytes"] == h && p["group"]["max_sender_bytes"] == h,
        "site replacement must send a full group from each helper",
    )?;
    let helper = rate(
        h,
        number(budget, "history_bytes")?,
        logical,
        number(budget, "repair_seconds")?,
    )?;
    let cap = number(budget, "quarter_link_150_bps")?;
    let floor = helper.div_ceil(4);
    let group = other("group")?;
    Ok(json!({
        "lanes":v["lanes"],"mode":v["mode"],"planning_only":true,"qualification":"none",
        "independence_proven":false,"usable_shared_bps":shared,
        "two_page_single_provision_bps":provision(two_pages)?,
        "one_page_data_bps":separate,"separate_provision_bps":provision(separate)?,
        "single":scenarios(single)?,"group":scenarios(group)?,
        "slow_helper":{"required_bps":helper,"even_path_floor_bps":floor,"usable_per_path_bps":cap,
            "shortfall_bps":helper.saturating_sub(cap.saturating_mul(4)),
            "excluded_even_without_points":floor>cap || group>shared},
        "assumptions":[
            "One decoded 4 KiB page per cold query; no construction, upkeep, address or fallback cost.",
            "Separate moves data only; proofs and visits stay shared. Without points is a zero-cost bound.",
            "One whole group lost, another withheld. Give a slow helper perfect balance over four direct paths."
        ]
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs() -> (Value, Value, Value) {
        let arm = json!({
            "lanes":4,"mode":"range","probe":{"probe":{"points":3}},
            "pricing":{
                "budget":{"history_bytes":10,"repair_seconds":1,"quarter_link_150_bps":2,
                    "usable_shared_150_bps":6157},
                "group_bytes":9,"group":{"lost_bytes":9,"max_sender_bytes":9},
                "foreground":{"point_bps":50},
                "container":{"single":{"with_split_bps":60},"group":{"with_split_bps":80}}
            }
        });
        let prior = json!({"pricing":{"evidence":{"arm":{"logical_bytes":10}},
            "budget":{"point_payload_bps":5},"point":{"proof_bytes":3,"visit_bytes":2}}});
        let pages = json!({"page_bytes":4096,"ideal_two_page_bps":12301});
        (arm, prior, pages)
    }

    #[test]
    fn offload_keeps_proof_cost_and_separate_recovery_windows() {
        let (arm, prior, pages) = inputs();
        let b = assess(&arm, &prior, &pages).unwrap();
        assert_eq!(b["one_page_data_bps"], 6144);
        assert_eq!(b["separate_provision_bps"], 7680);
        assert_eq!(b["two_page_single_provision_bps"], 15377);
        assert_eq!(b["single"]["one_page_shared_bps"], 6157);
        assert_eq!(b["single"]["one_page_provision_bps"], 7697);
        assert_eq!(b["single"]["one_page_shared_gap_bps"], 0);
        assert_eq!(b["group"]["one_page_shared_gap_bps"], 20);
        assert_eq!(b["group"]["separate_shared_bps"], 33);
        assert_eq!(b["group"]["without_points_bps"], 30);
        assert_eq!(b["slow_helper"]["even_path_floor_bps"], 3);
        assert_eq!(b["slow_helper"]["shortfall_bps"], 1);
        assert_eq!(b["slow_helper"]["excluded_even_without_points"], true);
    }

    #[test]
    fn balance_across_history_before_rounding_the_path_and_preserve_the_shared_limit() {
        let (mut arm, prior, pages) = inputs();
        let budget = &mut arm["pricing"]["budget"];
        budget["history_bytes"] = json!(17);
        budget["quarter_link_150_bps"] = json!(4);
        let b = assess(&arm, &prior, &pages).unwrap();
        assert_eq!(b["slow_helper"]["required_bps"], 16);
        assert_eq!(b["slow_helper"]["even_path_floor_bps"], 4);
        assert_eq!(b["slow_helper"]["excluded_even_without_points"], false);
        arm["pricing"]["budget"]["usable_shared_150_bps"] = json!(29);
        let b = assess(&arm, &prior, &pages).unwrap();
        assert_eq!(b["slow_helper"]["shortfall_bps"], 0);
        assert_eq!(b["slow_helper"]["excluded_even_without_points"], true);
    }

    #[test]
    fn refuse_missing_work_overflow_and_a_different_control() {
        let (mut arm, prior, pages) = inputs();
        let mut bad = pages.clone();
        bad["ideal_two_page_bps"] = json!(12300);
        assert!(assess(&arm, &prior, &bad).is_err());
        arm["pricing"]["group"]["max_sender_bytes"] = json!(8);
        assert!(assess(&arm, &prior, &pages).is_err());
        arm["pricing"]["group"]["max_sender_bytes"] = json!(9);
        arm["probe"]["probe"]["points"] = json!(u64::MAX);
        assert!(assess(&arm, &prior, &pages).is_err());
    }
}
