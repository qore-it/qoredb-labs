//! Feedback is a distinct input contract from an oblivious cyclic trace.
use super::{DAY, RAM, SLOTS, WEEK, memory::Route, price::Envelope};
use serde_json::{Value, json};

const BLOCK: u128 = 1024;

fn outputs(k: u128) -> u128 {
    (WEEK - DAY).div_ceil(k.min(SLOTS))
}

fn combinations(n: u128, d: u128) -> u128 {
    (0..d).fold(1, |v, i| v * (n - i) / (i + 1))
}

// The arrival family has every d-subset WITHIN a block. Each such
// subset can be named WEEK different ways, without spending old IDs.
fn pressure(n: u128, m: u128, d: u128) -> (u128, u128, u128, u128) {
    let blocks = m / BLOCK;
    let tuples = if d == 1 {
        m
    } else {
        blocks * combinations(BLOCK, d)
    };
    let namespace = n + tuples * WEEK;
    assert!(blocks > 0 && namespace < u128::MAX);
    let effective = if d == 1 { m } else { blocks * (BLOCK - d + 1) };
    let immediate = 1 + DAY / effective;
    let deferred = 1 + d * DAY / effective;
    let control = (d * (DAY + 1)).div_ceil(m);
    assert!(immediate <= deferred && control <= deferred);
    (
        immediate,
        deferred,
        control,
        u128::from(namespace.ilog2() + 1),
    )
}

pub fn report(n: u128, direct: &Envelope, exposed: &Envelope, free: &Envelope) -> Value {
    let mut cases = vec![];
    for copies in [1, 4] {
        let route = Route {
            copies,
            cells: false,
            front: false,
        };
        for d in [1u128, 2, 3, 4] {
            let bits = u128::from((d - 1).checked_ilog2().map_or(0, |v| v + 1));
            for paid in [true, false] {
                if d == 1 && !paid {
                    continue;
                }
                let charged = if paid { bits } else { 0 };
                let Some(m) = route.choice_homes(n, charged) else {
                    cases.push(json!({"copies":copies,"d":d,"choice_bits":charged,"excluded_by_memory":true}));
                    continue;
                };
                let (early, late, control, id_bits) = pressure(n, m, d);
                let pages = outputs(late);
                let guarantee = outputs(control);
                assert!(pages <= guarantee);
                cases.push(json!({"copies":copies,"d":d,"choice_bits":charged,
                    "min_homes":m,"public_namespace_bits":id_bits,
                    "early_max_size":early.min(SLOTS),"deferred_max_size":late.min(SLOTS),
                    "fullest_min_size":control.min(SLOTS),"early_floor":outputs(early),
                    "deferred_floor":pages,"fullest_ceiling":guarantee,
                    "direct":direct.rate(pages),"exposed":exposed.rate(pages),"free":free.rate(pages)}));
            }
        }
    }
    json!({"block":BLOCK,"cases":cases,"limits":{
        "direct":limit(n,direct),"exposed":limit(n,exposed),"free":limit(n,free)}})
}

fn limit(n: u128, curve: &Envelope) -> Value {
    let q = curve.ceiling().unwrap();
    let width = (WEEK - DAY).div_ceil(q);
    if width <= 1 {
        return json!({"required_width":1});
    }
    assert!(width <= SLOTS);
    let m = DAY / (width - 1);
    let cost = |m| outputs(1 + DAY / m);
    assert!(cost(m) <= q && cost(m + 1) > q);
    let ideal = Route {
        copies: 1,
        cells: false,
        front: false,
    };
    let entries = ideal.bytes(n, m);
    // If a local page number is paid, how many additional bits
    // could still be used to identify a choice? Give away all
    // headers, lookup overhead, buffer memory and redundancy.
    let budgets = [2u128, 3, 4].map(|d| {
        let blocks = d * DAY / ((BLOCK - d + 1) * (width - 1));
        let last = BLOCK * (blocks + 1) - 1;
        let test = |homes| outputs(pressure(n, homes, d).1);
        assert!(test(last) <= q && test(last + 1) > q);
        let floor = ideal.bytes(n, last);
        let spare = RAM.checked_sub(floor);
        json!({"choices":d,"max_homes":last,"local_bytes_floor":floor,
            "extra_bytes":spare,"extra_millibits_per_name":spare.map(|v|v*8000/n)})
    });
    json!({"required_width":width,"max_fixed_homes":m,"min_ideal_bytes":entries,
        "deferred_choice_budgets":budgets,
        "last":curve.rate(cost(m)),"next":curve.rate(cost(m+1))})
}
