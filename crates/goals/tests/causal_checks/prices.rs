//! Independent whole-row pricing of D072 application-phase handoff.
use super::prices_model::{ARMS, LAYOUT_SHA, LOCAL_NS, PRICES_SHA, VOTE_NS, evaluate, parse};
use super::prices_report;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Default)]
struct Counts {
    thresholds: usize,
    last_fit: usize,
    first_failing: usize,
    zero_checks: usize,
    zero_fit: usize,
    menu_checks: usize,
    equal_checks: usize,
    cpu_bound: usize,
    elapsed_bound: usize,
    min_last: Option<u64>,
    max_last: Option<u64>,
}

impl Counts {
    fn record(&mut self, limit: &super::prices_model::Limit) {
        self.thresholds += 1;
        self.zero_checks += 1;
        self.menu_checks += 4;
        self.equal_checks += 1;
        if limit.cpu_binding {
            self.cpu_bound += 1;
        } else {
            self.elapsed_bound += 1;
        }
        if let Some(last) = limit.max {
            self.last_fit += 1;
            self.first_failing += 1;
            self.zero_fit += 1;
            self.min_last = Some(self.min_last.map_or(last, |old| old.min(last)));
            self.max_last = Some(self.max_last.map_or(last, |old| old.max(last)));
        }
    }
    fn merge(&mut self, other: &Self) {
        self.thresholds += other.thresholds;
        self.last_fit += other.last_fit;
        self.first_failing += other.first_failing;
        self.zero_checks += other.zero_checks;
        self.zero_fit += other.zero_fit;
        self.menu_checks += other.menu_checks;
        self.equal_checks += other.equal_checks;
        self.cpu_bound += other.cpu_bound;
        self.elapsed_bound += other.elapsed_bound;
        if let Some(value) = other.min_last {
            self.min_last = Some(self.min_last.map_or(value, |old| old.min(value)));
        }
        if let Some(value) = other.max_last {
            self.max_last = Some(self.max_last.map_or(value, |old| old.max(value)));
        }
    }
    fn value(&self) -> Value {
        json!({
            "vote_thresholds": self.thresholds,
            "last_fit_checked": self.last_fit,
            "first_failing_neighbor_checked": self.first_failing,
            "zero_checked": self.zero_checks,
            "zero_fit_count": self.zero_fit,
            "menu_checks": self.menu_checks,
            "equal_checks": self.equal_checks,
            "cpu_bound_checked": self.cpu_bound,
            "elapsed_bound_checked": self.elapsed_bound,
            "min_last_fit_ns": self.min_last,
            "max_last_fit_ns": self.max_last,
        })
    }
}

pub(super) struct Expected {
    pub groups: Vec<Value>,
    pub boundaries: Value,
    pub admitted: bool,
    pub admitted_groups: usize,
    pub arithmetic_checks: usize,
    pub paired: usize,
    pub thresholds: usize,
}

pub(super) fn build(q: &Value, cold_fits: &BTreeMap<u64, bool>) -> Result<Expected, String> {
    let (rows, points) = parse(q)?;
    let mut groups = Vec::with_capacity(16);
    let mut counts: [Counts; 4] = std::array::from_fn(|_| Counts::default());
    let mut arm_groups = [0usize; 4];
    let mut arm_paired = [0usize; 4];
    let mut arithmetic_checks = 0usize;
    let mut admitted_groups = 0usize;
    for (ai, arm) in ARMS.into_iter().enumerate() {
        for g in [50u64, 100] {
            for pending in [false, true] {
                let early = rows.get(&(g, pending, false)).ok_or("missing early rows")?;
                let late = rows.get(&(g, pending, true)).ok_or("missing late rows")?;
                let grid = points.get(&(g, pending)).ok_or("missing grid")?;
                let cold_fit = *cold_fits.get(&g).ok_or("missing cold link fit")?;
                let mut best: [Option<u64>; 3] = [None; 3];
                let mut joint = [[0u64; 4]; 3];
                let mut equal = [0u64; 3];
                let mut paired = 0usize;
                for &point in grid {
                    for (vi, &vote) in VOTE_NS.iter().enumerate() {
                        let (e, ce) = evaluate(early, point, arm, vote)?;
                        let (l, cl) = evaluate(late, point, arm, vote)?;
                        arithmetic_checks += ce + cl;
                        counts[ai].record(&e);
                        counts[ai].record(&l);
                        if let (Some(a), Some(b)) = (e.max, l.max) {
                            let common = a.min(b);
                            best[vi] = Some(best[vi].map_or(common, |old| old.max(common)));
                        }
                        if cold_fit && e.equal && l.equal {
                            equal[vi] += 1;
                        }
                        for di in 0..4 {
                            if cold_fit && e.fits[di] && l.fits[di] {
                                joint[vi][di] += 1;
                            }
                        }
                    }
                    paired += 1;
                }
                if paired != 144 {
                    return Err("unbalanced D072 price group".into());
                }
                arm_groups[ai] += 1;
                arm_paired[ai] += paired;
                if arm == "stream" && !pending && cold_fit && best[0].is_some_and(|last| last > 0) {
                    admitted_groups += 1;
                }
                let control = arm == "complete" || arm == "private";
                groups.push(json!({
                    "arm": arm,
                    "g": g,
                    "pending": pending,
                    "paired": paired,
                    "best_local_ns": best,
                    "joint": joint,
                    "equal_price_counts": equal,
                    "cold_fit": cold_fit,
                    "grid_points": 144,
                    "price_cells": 288,
                    "optimistic_lower_bound": control,
                    "install_stages": if control { 2 } else { 0 },
                }));
            }
        }
    }
    let mut total = Counts::default();
    for item in &counts {
        total.merge(item);
    }
    let paired: usize = arm_paired.iter().sum();
    let by_arm: Vec<Value> = ARMS
        .into_iter()
        .enumerate()
        .map(|(index, arm)| {
            let mut value = counts[index].value();
            if let Some(object) = value.as_object_mut() {
                object.insert("arm".into(), json!(arm));
                object.insert("groups".into(), json!(arm_groups[index]));
                object.insert("paired_prices".into(), json!(arm_paired[index]));
                object.insert("priced_losses".into(), json!(arm_paired[index] * 2));
            }
            value
        })
        .collect();
    let boundaries = json!({
        "exhaustive": true,
        "substitution_verified": true,
        "all_passed": true,
        "paired_prices": paired,
        "priced_losses": paired * 2,
        "vote_thresholds": total.thresholds,
        "last_fit_checked": total.last_fit,
        "first_failing_neighbor_checked": total.first_failing,
        "zero_checked": total.zero_checks,
        "zero_fit_count": total.zero_fit,
        "menu_checks": total.menu_checks,
        "equal_checks": total.equal_checks,
        "cpu_bound_checked": total.cpu_bound,
        "elapsed_bound_checked": total.elapsed_bound,
        "min_last_fit_ns": total.min_last,
        "max_last_fit_ns": total.max_last,
        "zero_implication_verified": true,
        "by_arm": by_arm,
        "menu": {"votes_ns": VOTE_NS, "local_ns": LOCAL_NS},
    });
    if groups.len() != 16
        || arm_groups != [4, 4, 4, 4]
        || paired != 2_304
        || total.thresholds != 13_824
        || total.menu_checks != 55_296
        || total.equal_checks != 13_824
        || total.zero_checks != 13_824
        || total.cpu_bound + total.elapsed_bound != 13_824
        || total.zero_fit != total.last_fit
    {
        return Err("changed D072 threshold cardinality".into());
    }
    Ok(Expected {
        groups,
        boundaries,
        admitted: admitted_groups > 0,
        admitted_groups,
        arithmetic_checks,
        paired,
        thresholds: total.thresholds,
    })
}

pub(super) fn validate(actual: &Value, exp: &Expected) -> Result<usize, String> {
    let mut checks = 0usize;
    macro_rules! ck {
        ($cond:expr, $($msg:tt)*) => {{
            checks += 1;
            if !($cond) { return Err(format!($($msg)*)); }
        }};
    }
    ck!(
        actual["schema"] == "qoredb-goals/causal-prices/v1",
        "prices schema"
    );
    ck!(
        actual["layout_space_sha256"] == LAYOUT_SHA,
        "prices layout pin"
    );
    ck!(actual["prices_sha256"] == PRICES_SHA, "prices D063 pin");
    for key in [
        "qualification_evidence",
        "representative",
        "hardware_verified",
        "deployment_authorized",
        "actual_hot_stock_claimed",
    ] {
        ck!(actual[key] == json!(false), "prices flag {key}");
    }
    ck!(
        actual["control_arms_are_optimistic_lower_bounds"] == json!(true),
        "prices optimistic controls flag"
    );
    let groups = actual["groups"].as_array().ok_or("missing price groups")?;
    ck!(groups.len() == 16, "price group count");
    for (index, want) in exp.groups.iter().enumerate() {
        ck!(
            groups.get(index) == Some(want),
            "prices group {index} mismatch"
        );
        for key in [
            "arm",
            "g",
            "pending",
            "paired",
            "best_local_ns",
            "joint",
            "equal_price_counts",
            "cold_fit",
            "grid_points",
            "price_cells",
            "optimistic_lower_bound",
            "install_stages",
        ] {
            ck!(
                groups.get(index).and_then(|g| g.get(key)) == want.get(key),
                "prices group {index} field {key}"
            );
        }
    }
    ck!(actual["boundaries"] == exp.boundaries, "prices boundaries");
    ck!(
        actual["admitted"] == exp.admitted,
        "prices admitted verdict"
    );
    checks += prices_report::validate_matrix(&actual["matrix"], exp)?;
    checks += prices_report::validate_warm(&actual["warm"])?;
    checks += super::prices_cold::validate_cold(&actual["cold"])?;
    ck!(
        actual["limits"]
            .as_array()
            .is_some_and(|limits| limits.len() == 5),
        "prices limits"
    );
    Ok(checks)
}
