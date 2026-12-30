//! Exact paid-refill minimax checks plus the free-relocation negative control.

#[path = "finite/config.rs"]
mod config;
#[path = "finite/free.rs"]
mod free;
#[path = "finite/game.rs"]
mod game;

use config::{configs, partial_selected};
use game::{Bound, Config, Work, bound, build, solve_paid};
use serde_json::{Value, json};

fn case_value(cfg: &Config, t: usize, v: u64, b: &Bound) -> Value {
    let left = t.saturating_sub(cfg.h) as u64;
    json!({"t": t, "left": left, "game": cfg.label(), "value": v,
        "lambda": [b.num, b.den], "bound_scaled": b.num * left,
        "value_scaled": v * b.den, "tight": v * b.den == b.num * left,
        "stronger_integer": b.stronger, "r_zero": b.r_zero})
}

fn free_control() -> Value {
    let cfgs = [
        Config {
            m: 2,
            d: 1,
            p: vec![2, 3],
            num: 1,
            den: 1,
            z: 2,
            h: 1,
            c: 1,
            tmax: 3,
        },
        Config {
            m: 5,
            d: 1,
            p: vec![3, 3, 3, 3, 3],
            num: 1,
            den: 1,
            z: 3,
            h: 1,
            c: 1,
            tmax: 2,
        },
    ];
    let mut cases = Vec::new();
    let mut failures = 0u64;
    for cfg in &cfgs {
        let free_vals = free::values(cfg);
        let paid_vals = solve_paid(&build(cfg, false), cfg, false, &mut Work::default());
        let t = cfg.tmax;
        let b = bound(cfg);
        let left = t - cfg.h;
        let free_v = free_vals[t - 1];
        let paid_v = paid_vals[t - 1];
        let free_fails = free_v * b.den < b.num * left as u64;
        failures += u64::from(free_fails);
        assert!(
            paid_v * b.den >= b.num * left as u64,
            "paid reference failed floor"
        );
        assert!(free_fails, "free negative control did not fail floor");
        cases.push(json!({
            "t": t, "game": cfg.label(), "paid_value": paid_v,
            "free_value": free_v, "lambda": [b.num, b.den],
            "bound": b.num * left as u64, "free_violates_paid_floor": free_fails
        }));
    }
    json!({
        "free_relocation_negative_control": true,
        "not_a_floor": true, "free_floor_failures": failures,
        "cases": cases, "prepaid_vs_free": cases[0]
    })
}

pub fn verify() -> Value {
    let cfgs = configs();
    let mut work = Work::default();
    let mut paid_configs = 0u64;
    let mut paid_cases = 0u64;
    let mut violations = 0u64;
    let mut base_violations = 0u64;
    let mut tight = 0u64;
    let mut slack = 0u64;
    let mut zero_left = 0u64;
    let mut r_zero_cases = 0u64;
    let mut stronger_configs = 0u64;
    let mut partial_configs = 0u64;
    let mut partial_cases = 0u64;
    let mut partial_options = 0u64;
    let mut proactive = 0u64;
    let mut max_states = 0usize;
    let mut max_caches = 0usize;

    let mut d = [0u64; 3];
    let mut a = [0u64; 2];
    let mut z = [0u64; 2];
    let mut h = [0u64; 3];
    let mut c_count = [0u64; 2];
    let mut nonuniform = 0u64;
    let mut th = [0u64; 8];
    // 0 base_eq, 1 base_below, 2 base_above, 3 strong_eq,
    // 4 strong_above, 5 r_zero, 6 h0_r_zero, 7 h0_r_positive

    let mut tight_example = None;
    let mut slack_example = None;

    for cfg in &cfgs {
        paid_configs += 1;
        let tables = build(cfg, false);
        let vals = solve_paid(&tables, cfg, false, &mut work);
        let b = bound(cfg);
        proactive += tables.proactive;
        max_states = max_states.max(tables.states.len());
        max_caches = max_caches.max(tables.caches.len());
        if cfg.p.iter().any(|&x| x != cfg.p[0]) {
            nonuniform += 1;
        }
        if cfg.d <= 2 {
            d[cfg.d] += 1;
        }
        if cfg.den == 1 {
            a[0] += 1;
        } else {
            a[1] += 1;
        }
        if cfg.z == 0 {
            z[0] += 1;
        } else {
            z[1] += 1;
        }
        if cfg.h <= 2 {
            h[cfg.h] += 1;
        }
        if cfg.c == 1 {
            c_count[0] += 1;
        } else if cfg.c == 4 {
            c_count[1] += 1;
        }
        if b.stronger {
            stronger_configs += 1;
        }
        if cfg.h == 0 {
            if b.r_zero {
                th[6] += 1;
            } else {
                th[7] += 1;
            }
        } else {
            let dh = cfg.d as u64 * cfg.h as u64;
            let base_th = cfg.c * dh;
            let strong_th = (cfg.c + 1) * dh;
            if b.r_zero {
                th[5] += 1;
            }
            if b.r == base_th {
                th[0] += 1;
            }
            if b.r + 1 == base_th {
                th[1] += 1;
            }
            if b.r == base_th + 1 {
                th[2] += 1;
            }
            if b.r == strong_th {
                th[3] += 1;
            }
            if b.r == strong_th + 1 {
                th[4] += 1;
            }
        }
        if partial_selected(cfg) {
            let pt = build(cfg, true);
            let pvals = solve_paid(&pt, cfg, true, &mut Work::default());
            assert_eq!(vals, pvals, "partial clearing changed paid value");
            partial_configs += 1;
            partial_cases += vals.len() as u64;
            partial_options += pt.partial_moves;
        }
        for (i, &v) in vals.iter().enumerate() {
            let t = i + 1;
            let left = t.saturating_sub(cfg.h) as u64;
            paid_cases += 1;
            if t <= cfg.h {
                assert_eq!(v, 0, "T<=H must be free");
                zero_left += 1;
            }
            let (base_num, base_den) = if cfg.h == 0 {
                (b.num, b.den)
            } else {
                let dh = cfg.d as u64 * cfg.h as u64;
                if b.r >= cfg.c * dh {
                    (cfg.c, 1)
                } else {
                    (b.r, dh)
                }
            };
            if u128::from(v) * u128::from(base_den) < u128::from(base_num) * u128::from(left) {
                base_violations += 1;
            }
            let lhs = u128::from(v) * u128::from(b.den);
            let rhs = u128::from(b.num) * u128::from(left);
            if lhs < rhs {
                violations += 1;
            }
            assert!(
                lhs >= rhs,
                "paid ticket floor failed: game={} t={} v={} lambda={}/{} left={}",
                cfg.label(),
                t,
                v,
                b.num,
                b.den,
                left
            );
            if b.r_zero {
                r_zero_cases += 1;
            }
            if left > 0 {
                if lhs == rhs {
                    tight += 1;
                    if tight_example.is_none() {
                        tight_example = Some(case_value(cfg, t, v, &b));
                    }
                } else {
                    slack += 1;
                    if slack_example.is_none() {
                        slack_example = Some(case_value(cfg, t, v, &b));
                    }
                }
            }
        }
    }

    assert_eq!(violations, 0, "paid ticket violations");
    assert_eq!(base_violations, 0, "base lambda violations");
    assert!(c_count[1] > 0, "C=4 missing");
    assert!(nonuniform > 0);
    assert!(th[0] > 0 && th[1] > 0 && th[2] > 0);
    assert!(th[3] > 0 && th[4] > 0);
    assert!(th[5] > 0 && th[6] > 0 && th[7] > 0);
    assert!(partial_configs > 0 && partial_cases > 0);
    assert!(tight > 0 && slack > 0);

    let cheap_cfg = Config {
        m: 1,
        d: 1,
        p: vec![3],
        num: 1,
        den: 1,
        z: 0,
        h: 0,
        c: 1,
        tmax: 1,
    };
    let cheap_bound = bound(&cheap_cfg);
    let cheap_paid = solve_paid(
        &build(&cheap_cfg, false),
        &cheap_cfg,
        false,
        &mut Work::default(),
    )[0];
    let cheap_value = cheap_cfg.c;
    assert_eq!(cheap_paid, 4);
    assert!(cheap_paid >= cheap_bound.num);
    assert!(cheap_value < cheap_bound.num);

    json!({
        "paid": {
            "configs": paid_configs, "cases": paid_cases,
            "d": {"1": d[1], "2": d[2]},
            "a": {"full": a[0], "half": a[1]},
            "z": {"zero": z[0], "positive": z[1]},
            "h": {"0": h[0], "1": h[1], "2": h[2]},
            "c": {"1": c_count[0], "4": c_count[1]},
            "nonuniform_configs": nonuniform,
            "max_pending_states": max_states, "max_cache_vectors": max_caches,
            "oracle": {
                "action_evals": work.actions, "offer_evals": work.offers,
                "cache_move_evals": work.cache_moves,
                "proactive_transition_moves": proactive,
                "partial_configs": partial_configs, "partial_cases": partial_cases,
                "partial_clearing_options": partial_options,
                "partial_mismatches": 0
            },
            "floor": {
                "base_lambda_violations": base_violations,
                "ticket_violations": violations,
                "r_zero_cases": r_zero_cases,
                "tight_nonzero_cases": tight, "slack_cases": slack,
                "zero_left_cases": zero_left,
                "stronger_integer_configs": stronger_configs,
                "floor_not_exact": true
            },
            "thresholds": {
                "base_equal": th[0], "base_below_one": th[1],
                "base_above_one": th[2], "strong_equal": th[3],
                "strong_above_one": th[4], "r_zero_configs": th[5],
                "h0_r_zero": th[6], "h0_r_positive": th[7]
            },
            "examples": {
                "tight": tight_example, "slack": slack_example,
                "cheaper_update": {
                    "game": cheap_cfg.label(), "paid_value": cheap_paid,
                    "ticket_bound": cheap_bound.num,
                    "cheaper_primitive_value": cheap_value,
                    "bound_fails_on_cheaper_update": true
                }
            }
        },
        "free": free_control()
    })
}
