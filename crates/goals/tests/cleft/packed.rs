//! A static upper control with implicit page numbers. No select directory.
use super::advice;
use serde_json::{Value, json};

fn shape(m: u128) -> (u32, u128) {
    assert!(m >= 2);
    let hi = u128::BITS - (m - 1).leading_zeros();
    let low = 128 - hi;
    let bits = m * u128::from(low) + (1u128 << hi) + m - 1;
    (low, bits)
}

fn bytes(n: u128, b: u128, r: u128) -> u128 {
    let m = n.div_ceil(b * r) - 1;
    let size = shape(m).1.div_ceil(8);
    assert!(size >= advice::bytes(n, b, r) && size <= 16 * m);
    size
}

fn roundtrip(cuts: &[u128]) -> usize {
    let (low, bits) = shape(cuts.len() as u128);
    let mut buf = vec![0u8; bits.div_ceil(8) as usize];
    let start = low as usize * cuts.len();
    let mut set = |i: usize| buf[i / 8] |= 1 << (i % 8);
    for (j, &x) in cuts.iter().enumerate() {
        for k in 0..low as usize {
            if x & (1 << k) != 0 {
                set(j * low as usize + k);
            }
        }
        set(start + j + (x >> low) as usize);
    }
    let get = |i: usize| (buf[i / 8] >> (i % 8)) & 1;
    let mut out = vec![];
    for pos in start..bits as usize {
        if get(pos) != 0 {
            let j = out.len();
            let mut x = ((pos - start - j) as u128) << low;
            for k in 0..low as usize {
                x |= u128::from(get(j * low as usize + k)) << k;
            }
            out.push(x);
        }
    }
    assert_eq!(out, cuts);
    let mut checks = 0;
    for &x in cuts {
        for key in [x.saturating_sub(1), x, x.saturating_add(1)] {
            assert_eq!(
                out.partition_point(|&v| v <= key),
                cuts.iter().filter(|&&v| v <= key).count()
            );
            checks += 1;
        }
    }
    checks
}

pub fn control(n: u128, cap: u128) -> Value {
    let mut rows = vec![];
    for copies in [1, 4] {
        for r in 1..=4 {
            let cost = |b| copies * bytes(n, b, r);
            let first = (2..=2048).find(|&b| cost(b) <= cap).unwrap();
            assert!(cost(first - 1) > cap);
            rows.push(json!({"copies":copies,"r":r,"first":first,
                "previous_bytes":cost(first-1),"bytes":cost(first)}));
        }
    }
    let mut checks = 0;
    for m in 2..=64 {
        let low = (0..m).collect::<Vec<u128>>();
        let high = (0..m).map(|j| u128::MAX - (m - 1 - j)).collect::<Vec<_>>();
        let broad = (0..m)
            .map(|j| j * (u128::MAX / (m - 1)))
            .collect::<Vec<_>>();
        for cuts in [low, high, broad] {
            checks += roundtrip(&cuts);
        }
    }
    json!({"checks":checks,"thresholds":rows})
}
