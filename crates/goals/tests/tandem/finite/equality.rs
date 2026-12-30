use serde_json::{Value, json};

use super::{bound, count_fits, factorial, fits, permutations};

// Fix the chronological layout. Advice only identifies the four
// names in the first block. The other block is its complement.
pub(super) fn all_blocks() -> Value {
    let handles = [1, 1, 2, 2, 4, 4, 8, 8];
    let mut histogram = [0u16; 256];
    let orders = permutations(8);
    for order in &orders {
        let mut mask = 0;
        for (i, &h) in order.iter().enumerate() {
            if h < 4 {
                mask |= 1 << i;
            }
        }
        let ids: [u16; 8] = std::array::from_fn(|i| if mask & (1 << i) != 0 { 3 } else { 12 });
        assert!(fits(&ids, &handles, order, 2, 4));
        histogram[mask] += 1;
    }
    let states = histogram.iter().filter(|&&n| n > 0).count();
    let largest = u128::from(*histogram.iter().max().unwrap());
    assert_eq!(largest, bound(1, 8, 2, 2));
    assert_eq!(states as u128 * largest, factorial(8));
    json!({"states":states,"assignments_each":largest,"permutations":orders.len()})
}

fn block_state(n: usize, b: usize, wide: usize, wide_is_id: bool) -> (Vec<u16>, Vec<u16>, usize) {
    let blocks = n / (wide * b);
    let pages = n / b;
    assert_eq!(blocks * wide, pages);
    let mut ids = Vec::with_capacity(n);
    let mut handles = Vec::with_capacity(n);
    for block in 0..blocks {
        let start = block * wide;
        let mask = ((1u16 << wide) - 1) << start;
        if wide_is_id {
            for _ in 0..wide * b {
                ids.push(mask);
            }
            for p in 0..wide {
                for _ in 0..b {
                    handles.push(1u16 << (start + p));
                }
            }
        } else {
            for p in 0..wide {
                for _ in 0..b {
                    ids.push(1u16 << (start + p));
                }
            }
            for _ in 0..wide * b {
                handles.push(mask);
            }
        }
    }
    (ids, handles, pages)
}

pub(super) fn checks() -> Value {
    let shapes = [(4, 2, 2), (8, 2, 2), (4, 2, 1), (6, 2, 3), (2, 1, 2)];
    let mut rows = Vec::new();
    for (n, b, wide) in shapes {
        let (ids, handles, pages) = block_state(n, b, wide, true);
        let perms = permutations(n);
        let k = count_fits(&ids, &handles, &perms, b, pages);
        let b1 = bound(1, n, wide, b);
        let b2 = bound(wide, n, 1, b);
        assert_eq!(k as u128, b1);
        assert!(k as u128 <= b2);
        rows.push(json!({
            "n": n, "capacity": b, "f": wide, "r": 1, "pages": pages,
            "blocks": n / (wide * b), "covered": k,
            "bound_handle_choices": b1 as u64,
            "bound_id_choices": b2 as u64,
            "tight": "handle_choices",
            "nontrivial_vs_factorial": b1 < factorial(n as u64)
        }));
    }
    for (n, b, wide) in shapes {
        let (ids, handles, pages) = block_state(n, b, wide, false);
        let perms = permutations(n);
        let k = count_fits(&ids, &handles, &perms, b, pages);
        let b1 = bound(wide, n, 1, b);
        let b2 = bound(1, n, wide, b);
        assert_eq!(k as u128, b2);
        assert!(k as u128 <= b1);
        rows.push(json!({
            "n": n, "capacity": b, "f": 1, "r": wide, "pages": pages,
            "blocks": n / (wide * b), "covered": k,
            "bound_handle_choices": b1 as u64,
            "bound_id_choices": b2 as u64,
            "tight": "id_choices",
            "nontrivial_vs_factorial": b2 < factorial(n as u64)
        }));
    }
    Value::Array(rows)
}
