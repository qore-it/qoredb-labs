//! Exhaustive small-case checks for two-sided candidate page lists.

#[path = "finite/equality.rs"]
mod equality;
#[path = "finite/examples.rs"]
mod examples;

use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Grid {
    n: usize,
    b: usize,
    f: usize,
    r: usize,
    pages: usize,
}

fn factorial(n: u64) -> u128 {
    (1..=n).map(u128::from).product()
}

fn factorial_u64(n: u64) -> u64 {
    (1..=n).product()
}

fn ipow(mut base: u128, mut exp: usize) -> u128 {
    let mut out = 1u128;
    while exp > 0 {
        if exp & 1 == 1 {
            out = out.checked_mul(base).expect("bound power overflow");
        }
        exp >>= 1;
        if exp > 0 {
            base = base.checked_mul(base).expect("bound power overflow");
        }
    }
    out
}

fn bound(choice: usize, n: usize, degree: usize, b: usize) -> u128 {
    let m = degree * b;
    assert!(
        m > 0 && n.is_multiple_of(m),
        "bound shape must be divisible"
    );
    let p = ipow(choice as u128, n);
    let f = ipow(factorial(m as u64), n / m);
    p.checked_mul(f).expect("bound overflow")
}

fn permutations(n: usize) -> Vec<Vec<usize>> {
    if n < 2 {
        return vec![(0..n).collect()];
    }
    let mut a: Vec<usize> = (0..n).collect();
    let mut out = Vec::new();
    loop {
        out.push(a.clone());
        let mut i = n - 1;
        while i > 0 && a[i - 1] >= a[i] {
            i -= 1;
        }
        if i == 0 {
            return out;
        }
        let mut j = n - 1;
        while a[j] <= a[i - 1] {
            j -= 1;
        }
        a.swap(i - 1, j);
        a[i..].reverse();
    }
}

fn subsets(pages: usize, size: usize) -> Vec<u16> {
    (0u32..1u32 << pages)
        .filter(|m| m.count_ones() == size as u32)
        .map(|m| m as u16)
        .collect()
}

fn labeled_count(items: &[u16]) -> u64 {
    let mut denom = 1u64;
    let mut i = 0;
    while i < items.len() {
        let mut j = i + 1;
        while j < items.len() && items[j] == items[i] {
            j += 1;
        }
        denom *= factorial_u64((j - i) as u64);
        i = j;
    }
    factorial_u64(items.len() as u64) / denom
}

fn multisets(types: &[u16], n: usize) -> Vec<(Vec<u16>, u64)> {
    fn rec(
        types: &[u16],
        n: usize,
        start: usize,
        cur: &mut Vec<u16>,
        out: &mut Vec<(Vec<u16>, u64)>,
    ) {
        if cur.len() == n {
            let weight = labeled_count(cur);
            out.push((cur.clone(), weight));
            return;
        }
        for idx in start..types.len() {
            cur.push(types[idx]);
            rec(types, n, idx, cur, out);
            cur.pop();
        }
    }
    let mut out = Vec::new();
    rec(types, n, 0, &mut Vec::new(), &mut out);
    out
}

fn fits(ids: &[u16], handles: &[u16], perm: &[usize], b: usize, pages: usize) -> bool {
    let n = perm.len();
    let mut opts = Vec::with_capacity(n);
    for (i, &h) in perm.iter().enumerate() {
        let common = ids[i] & handles[h];
        if common == 0 {
            return false;
        }
        opts.push(common);
    }
    opts.sort_unstable_by_key(|m| m.count_ones());

    fn rec(idx: usize, opts: &[u16], load: &mut [usize], b: usize) -> bool {
        if idx == opts.len() {
            return true;
        }
        let mut m = opts[idx];
        while m != 0 {
            let bit = m & m.wrapping_neg();
            let page = bit.trailing_zeros() as usize;
            if load[page] < b {
                load[page] += 1;
                if rec(idx + 1, opts, load, b) {
                    load[page] -= 1;
                    return true;
                }
                load[page] -= 1;
            }
            m &= m - 1;
        }
        false
    }

    let mut load = vec![0usize; pages];
    rec(0, &opts, &mut load, b)
}

fn count_fits(ids: &[u16], handles: &[u16], perms: &[Vec<usize>], b: usize, pages: usize) -> u64 {
    perms
        .iter()
        .filter(|perm| fits(ids, handles, perm, b, pages))
        .count() as u64
}

struct Row {
    spec: Grid,
    states: u64,
    labeled_states: u64,
    permutations: u64,
    checks: u64,
    max_k: u64,
    bound_handle: u128,
    bound_id: u128,
    tight_handle: u64,
    tight_id: u64,
    full_cover_classes: u64,
    full_cover_labeled: u64,
    max_id: Vec<u16>,
    max_handle: Vec<u16>,
}

fn run_grid(g: Grid) -> Row {
    assert!(g.n.is_multiple_of(g.f * g.b) && g.n.is_multiple_of(g.r * g.b));
    let perms = permutations(g.n);
    let id_types = subsets(g.pages, g.f);
    let handle_types = subsets(g.pages, g.r);
    let id_sets = multisets(&id_types, g.n);
    let handle_sets = multisets(&handle_types, g.n);
    let bound_handle = bound(g.r, g.n, g.f, g.b);
    let bound_id = bound(g.f, g.n, g.r, g.b);
    let permutation_count = perms.len() as u64;
    let mut states = 0u64;
    let mut checks = 0u64;
    let mut max_k = 0u64;
    let mut tight_handle = 0u64;
    let mut tight_id = 0u64;
    let mut full_cover_classes = 0u64;
    let mut full_cover_labeled = 0u64;
    let mut max_id = Vec::new();
    let mut max_handle = Vec::new();
    let mut id_weight_sum = 0u64;
    let mut handle_weight_sum = 0u64;
    for (ids, weight) in &id_sets {
        id_weight_sum += weight;
        assert_eq!(labeled_count(ids), *weight);
    }
    for (handles, weight) in &handle_sets {
        handle_weight_sum += weight;
        assert_eq!(labeled_count(handles), *weight);
    }
    for (ids, id_weight) in &id_sets {
        for (handles, handle_weight) in &handle_sets {
            states += 1;
            let k = count_fits(ids, handles, &perms, g.b, g.pages);
            checks += permutation_count;
            assert!(k as u128 <= bound_handle, "handle bound violated");
            assert!(k as u128 <= bound_id, "id bound violated");
            if k as u128 == bound_handle {
                tight_handle += 1;
            }
            if k as u128 == bound_id {
                tight_id += 1;
            }
            if k > max_k {
                max_k = k;
                max_id = ids.clone();
                max_handle = handles.clone();
            }
            if k == permutation_count {
                full_cover_classes += 1;
                full_cover_labeled += id_weight * handle_weight;
            }
        }
    }
    assert_eq!(id_weight_sum, (id_types.len() as u64).pow(g.n as u32));
    assert_eq!(
        handle_weight_sum,
        (handle_types.len() as u64).pow(g.n as u32)
    );
    let labeled_states = id_weight_sum * handle_weight_sum;
    if g.f == 1 && g.r == 1 {
        let page_colours = ipow(factorial(g.b as u64), g.n / g.b);
        assert_eq!(max_k as u128, page_colours, "f=r=1 Page Colours max");
    }
    Row {
        spec: g,
        states,
        labeled_states,
        permutations: permutation_count,
        checks,
        max_k,
        bound_handle,
        bound_id,
        tight_handle,
        tight_id,
        full_cover_classes,
        full_cover_labeled,
        max_id,
        max_handle,
    }
}

fn row_value(r: &Row) -> Value {
    json!({
        "n": r.spec.n, "capacity": r.spec.b, "f": r.spec.f, "r": r.spec.r,
        "pages": r.spec.pages, "states": r.states,
        "labeled_states": r.labeled_states, "permutations": r.permutations,
        "checks": r.checks, "max_covered": r.max_k,
        "bound_handle_choices": r.bound_handle as u64,
        "bound_id_choices": r.bound_id as u64,
        "tight_handle_classes": r.tight_handle, "tight_id_classes": r.tight_id,
        "full_cover_classes": r.full_cover_classes,
        "full_cover_labeled_states": r.full_cover_labeled,
        "max_state": {"id_masks": r.max_id, "handle_masks": r.max_handle}
    })
}

pub fn verify() -> Value {
    let specs = [
        Grid {
            n: 2,
            b: 2,
            f: 1,
            r: 1,
            pages: 4,
        },
        Grid {
            n: 4,
            b: 2,
            f: 1,
            r: 1,
            pages: 4,
        },
        Grid {
            n: 4,
            b: 2,
            f: 2,
            r: 1,
            pages: 4,
        },
        Grid {
            n: 4,
            b: 2,
            f: 1,
            r: 2,
            pages: 4,
        },
        Grid {
            n: 4,
            b: 2,
            f: 2,
            r: 2,
            pages: 4,
        },
        Grid {
            n: 4,
            b: 2,
            f: 2,
            r: 1,
            pages: 2,
        },
        Grid {
            n: 2,
            b: 1,
            f: 2,
            r: 1,
            pages: 3,
        },
    ];
    let rows: Vec<Row> = specs.iter().map(|&g| run_grid(g)).collect();
    let small = rows
        .iter()
        .find(|r| {
            r.spec
                == Grid {
                    n: 4,
                    b: 2,
                    f: 2,
                    r: 1,
                    pages: 2,
                }
        })
        .expect("small full-cover case");
    assert_eq!(small.full_cover_classes, 1);
    assert_eq!(small.full_cover_labeled, 6);
    assert_eq!(small.labeled_states, 16);
    assert_eq!(small.max_k, 24);
    let states: u64 = rows.iter().map(|r| r.states).sum();
    let labeled: u64 = rows.iter().map(|r| r.labeled_states).sum();
    let checks: u64 = rows.iter().map(|r| r.checks).sum();
    let values: Vec<Value> = rows.iter().map(row_value).collect();
    json!({
        "exhaustive": values,
        "equal_symmetry_scope": "ID/handle label symmetry collapsed to sorted multisets; page labels fixed",
        "states": states,
        "labeled_states": labeled,
        "permutation_checks": checks,
        "bound_violations": 0,
        "equality_block_layouts": equality::checks(),
        "eight_name_cover":equality::all_blocks(),
        "overlap_not_sufficient": examples::overlap(),
        "weaker_counts": examples::weaker(),
        "all_assignment_cover_small_case": {
            "n": 4, "capacity": 2, "f": 2, "r": 1, "pages": 2,
            "labeled_states": 16, "covering_labeled_states": 6,
            "covering_classes": 1, "permutations_each": 24
        }
    })
}
