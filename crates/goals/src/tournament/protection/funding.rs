use super::*;

fn divide(load: Load, percent: u64) -> (Load, Load) {
    let retained = |x: u64| (x * (100 - percent)).div_ceil(100);
    let separate = |x: u64| ((x - retained(x)) * 5).div_ceil(4);
    (
        Load {
            pool: retained(load.pool),
            source: retained(load.source),
            target: retained(load.target),
            wire: retained(load.wire),
            ..load
        },
        Load {
            pool: separate(load.pool),
            source: separate(load.source),
            target: separate(load.target),
            wire: separate(load.wire),
            ..Load::default()
        },
    )
}

fn fits(p: &Value) -> Result<bool> {
    let verdict = p["at_300"]["fits"]
        .as_bool()
        .ok_or_else(|| GoalError::Invalid("missing calendar".into()))?;
    ensure(
        p["point"]["fits"] == verdict
            && p["point"]["owners"] == 3
            && p["point"]["lanes"] == 8
            && p["at_300"]["observations"]
                .as_array()
                .is_some_and(|a| a.len() == 7),
        "changed shared capacity",
    )?;
    Ok(verdict)
}

pub(super) fn compare(priced: &[u8], traffic: Load) -> Result<Value> {
    let evaluate = |p| custody::sweep(priced, divide(traffic, p).0);
    let shared = evaluate(0)?;
    if fits(&shared)? {
        let dedicated = if traffic.pool == 0 {
            shared.clone()
        } else {
            evaluate(100)?
        };
        return Ok(json!({"shared":shared,"minimum_dedicated_pct":0,
            "fully_separate":dedicated,"full_capacity":divide(traffic,100).1,
            "dedicated_capacity":Load::default(),"at_minimum":null,"previous":null}));
    }
    let dedicated = evaluate(100)?;
    if !fits(&dedicated)? {
        return Ok(json!({"shared":shared,"minimum_dedicated_pct":null,
            "fully_separate":dedicated,"full_capacity":divide(traffic,100).1,
            "dedicated_capacity":null,"at_minimum":null,"previous":dedicated}));
    }
    let (mut lo, mut hi) = (0, 100);
    let mut previous = shared.clone();
    let mut passing = dedicated.clone();
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        let cell = evaluate(mid)?;
        if fits(&cell)? {
            hi = mid;
            passing = cell;
        } else {
            lo = mid;
            previous = cell;
        }
    }
    ensure(
        hi == lo + 1 && !fits(&previous)? && fits(&passing)?,
        "missing funding boundary",
    )?;
    Ok(json!({"shared":shared,"minimum_dedicated_pct":hi,
        "fully_separate":dedicated,"full_capacity":divide(traffic,100).1,
        "dedicated_capacity":divide(traffic,hi).1,"at_minimum":passing,"previous":previous}))
}

#[test]
fn rounding_cannot_make_work_disappear() {
    let load = Load {
        pool: 101,
        source: 42,
        target: 13,
        wire: 127,
        space: 310,
        memory: 36,
    };
    for q in 0..=100 {
        let (a, b) = divide(load, q);
        assert_eq!((a.space, a.memory), (310, 36));
        assert_eq!((b.space, b.memory), (0, 0));
        for (x, kept, extra) in [
            (101, a.pool, b.pool),
            (42, a.source, b.source),
            (13, a.target, b.target),
            (127, a.wire, b.wire),
        ] {
            assert_eq!(kept + extra * 4 / 5, x);
            assert!(extra == 0 || kept + (extra - 1) * 4 / 5 < x);
        }
    }
}
