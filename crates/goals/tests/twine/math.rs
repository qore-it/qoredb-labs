//! Independent Twine arithmetic controls over F_337: geometry bounds,
//! first-difference rules, hard inputs and equality/single-byte/smaller-field controls.

use serde_json::{Value, json};

pub const Q: u16 = 337;
pub const PAGE_BYTES: usize = 512;
pub const SLOT_AREA_BYTES: usize = 504;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub coordinate: u16,
    pub value: u16,
    pub code: u32,
    pub failed_before: usize,
    pub comparisons: u64,
}

pub fn is_prime(n: u32) -> bool {
    if n < 2 {
        return false;
    }
    let mut d = 2u32;
    while d * d <= n {
        if n.is_multiple_of(d) {
            return false;
        }
        d += 1;
    }
    true
}

pub fn eval_q(suffix: &[u8], a: u16, q: u16) -> u16 {
    let mut value = 0u32;
    let a = u32::from(a);
    let q = u32::from(q);
    for &byte in suffix {
        value = (value * a + u32::from(byte)) % q;
    }
    value as u16
}

pub fn eval_at(suffix: &[u8], a: u16) -> u16 {
    eval_q(suffix, a, Q)
}

pub fn find_rule_q(new: &[u8], old: &[Vec<u8>], q: u16) -> Option<Found> {
    let mut comparisons = 0u64;
    for a in 0..q {
        let value = eval_q(new, a, q);
        let mut ok = true;
        for candidate in old {
            comparisons += 1;
            if eval_q(candidate, a, q) == value {
                ok = false;
                break;
            }
        }
        if ok {
            return Some(Found {
                coordinate: a,
                value,
                code: u32::from(q) * u32::from(a) + u32::from(value),
                failed_before: usize::from(a),
                comparisons,
            });
        }
    }
    None
}

pub fn find_rule(new: &[u8], old: &[Vec<u8>]) -> Option<Found> {
    find_rule_q(new, old, Q)
}

pub fn bits_needed(space: u64) -> u32 {
    assert!(space >= 1);
    let mut bits = 0u32;
    let mut value = space - 1;
    while value > 0 {
        bits += 1;
        value >>= 1;
    }
    bits
}

fn pow_mod(base: u32, mut exp: u32, modulus: u32) -> u32 {
    let mut result = 1u64;
    let mut b = u64::from(base % modulus);
    let m = u64::from(modulus);
    while exp > 0 {
        if exp & 1 == 1 {
            result = result * b % m;
        }
        b = b * b % m;
        exp >>= 1;
    }
    result as u32
}

fn prime_factors(mut n: u32) -> Vec<u32> {
    let mut out = Vec::new();
    let mut d = 2u32;
    while d * d <= n {
        if n.is_multiple_of(d) {
            out.push(d);
            while n.is_multiple_of(d) {
                n /= d;
            }
        }
        d += 1;
    }
    if n > 1 {
        out.push(n);
    }
    out
}

fn primitive_root(q: u32) -> u32 {
    let phi = q - 1;
    let factors = prime_factors(phi);
    for g in 2..q {
        if factors.iter().all(|&p| pow_mod(g, phi / p, q) != 1) {
            return g;
        }
    }
    panic!("no primitive root for {q}");
}

fn log_table(q: u32, g: u32) -> Vec<u32> {
    let mut logs = vec![0u32; q as usize];
    let mut value = 1u32;
    for exp in 0..q - 1 {
        logs[value as usize] = exp;
        value = value * g % q;
    }
    logs
}

fn best_coset_cover(logs: &[u32], selected: usize, cosets: usize) -> (usize, u32) {
    let leave = cosets - selected;
    let mut best_first = 0usize;
    let mut best_mask = 0u32;
    fn walk(
        next: usize,
        need: usize,
        mask: u32,
        logs: &[u32],
        best_first: &mut usize,
        best_mask: &mut u32,
    ) {
        if need == 0 {
            let mut first = Q as usize;
            for a in 1..Q {
                let id = (logs[a as usize] % 28) as usize;
                if mask & (1 << id) != 0 {
                    first = a as usize;
                    break;
                }
            }
            if first > *best_first {
                *best_first = first;
                *best_mask = mask;
            }
            return;
        }
        for id in next..=28 - need {
            walk(
                id + 1,
                need - 1,
                mask | (1 << id),
                logs,
                best_first,
                best_mask,
            );
        }
    }
    walk(0, leave, 0, logs, &mut best_first, &mut best_mask);
    (best_first, best_mask)
}

fn hard_disjoint(b: usize, ordinal_bytes: usize, g: u32, logs: &[u32]) -> Value {
    let s = 13usize;
    let d = 12usize;
    assert!(b <= 27);
    let selected_cosets = b - 1;
    let (first_success, excluded) = best_coset_cover(logs, selected_cosets, 28);
    let new = vec![0u8; s];
    let mut old = Vec::new();
    // One degree-12 member matching the new zero polynomial only at coordinate 0.
    let root0 = 82u32;
    let mut bytes = vec![0u8; s];
    let leading = u32::from(Q) - root0;
    assert!(leading <= 255);
    bytes[0] = leading as u8;
    old.push(bytes);
    let mut match_sets: Vec<Vec<u16>> = vec![vec![0]];
    for id in 0..28usize {
        if excluded & (1 << id) != 0 {
            continue;
        }
        let r = pow_mod(g, 12 * id as u32, u32::from(Q));
        let mut c = 82u32;
        while c < u32::from(Q) && (c * r % u32::from(Q)) > 255 {
            c += 1;
        }
        assert!(c < u32::from(Q), "byte-encodable scaling");
        let mut bytes = vec![0u8; s];
        let leading = u32::from(Q) - c;
        let constant = c * r % u32::from(Q);
        assert!(leading <= 255 && constant <= 255);
        bytes[0] = leading as u8;
        bytes[s - 1] = constant as u8;
        // Verify the zero set is exactly coset id.
        let mut roots = Vec::new();
        for a in 0..Q {
            if eval_at(&bytes, a) == eval_at(&new, a) {
                assert_ne!(a, 0);
                assert_eq!(logs[a as usize] % 28, id as u32, "coset root");
                roots.push(a);
            }
        }
        assert_eq!(roots.len(), d, "twelve distinct roots");
        old.push(bytes);
        match_sets.push(roots);
    }
    assert_eq!(old.len(), b);
    let mut seen = vec![false; usize::from(Q)];
    let mut union = 0usize;
    for set in &match_sets {
        for &a in set {
            assert!(!seen[usize::from(a)], "disjoint match coordinates");
            seen[usize::from(a)] = true;
            union += 1;
        }
    }
    let found = find_rule(&new, &old).expect("field bound admits a separating coordinate");
    assert_eq!(found.coordinate as usize, first_success);
    assert_eq!(found.failed_before, first_success);
    assert_eq!(found.value, 0);
    assert_eq!(found.code, u32::from(Q) * u32::from(found.coordinate));
    assert_eq!(union, 1 + selected_cosets * d);
    for candidate in &old {
        assert_ne!(eval_at(candidate, found.coordinate), found.value);
    }
    let slot_bytes = s + ordinal_bytes;
    json!({
        "high_bits": 24,
        "suffix_bytes": s,
        "degree": d,
        "ordinal_bytes": ordinal_bytes,
        "capacity": SLOT_AREA_BYTES / slot_bytes,
        "page_members": b,
        "match_coordinates_per_member": match_sets.iter().map(|s| s.len()).collect::<Vec<_>>(),
        "match_coordinates_disjoint": true,
        "union_blocked_coordinates": union,
        "successful_coordinates": usize::from(Q) - union,
        "first_success_coordinate": found.coordinate,
        "failed_earlier_coordinates": found.failed_before,
        "packed_code": found.code,
        "rule_comparisons": found.comparisons,
        "worst_source_comparisons": (found.failed_before + 1) * b,
        "source_suffix_bytes": b * s,
        "source_slot_bytes": b * slot_bytes,
        "source_page_bytes": PAGE_BYTES,
        "root_bound": b * d,
        "field_headroom": usize::from(Q) - b * d
    })
}

fn small_field_control() -> Value {
    let q = 251u16;
    assert!(is_prime(u32::from(q)));
    let s = 11usize;
    let d = 10usize;
    let g = primitive_root(u32::from(q));
    let new = vec![0u8; s];
    let mut old = Vec::new();
    let mut bytes = vec![0u8; s];
    bytes[0] = (u32::from(q) - 1) as u8;
    old.push(bytes);
    for k in 0..25u32 {
        let r = pow_mod(g, 10 * k, u32::from(q));
        let mut bytes = vec![0u8; s];
        bytes[0] = 250;
        bytes[s - 1] = r as u8;
        old.push(bytes);
    }
    assert_eq!(old.len(), 26);
    assert!(
        find_rule_q(&new, &old, q).is_none(),
        "q=251 has no free coordinate"
    );
    let over_337 = find_rule(&new, &old).expect("337 still separates");
    assert!(over_337.failed_before < 337);
    for candidate in &old {
        assert_ne!(eval_at(candidate, over_337.coordinate), over_337.value);
    }
    json!({
        "field": q,
        "prime": true,
        "choice_space": u32::from(q) * u32::from(q),
        "choice_bits": bits_needed(u64::from(q) * u64::from(q)),
        "high_bits": 40,
        "suffix_bytes": s,
        "degree": d,
        "members": old.len(),
        "root_bound": old.len() * d,
        "field_headroom": i64::from(q) - (old.len() * d) as i64,
        "construction": "zero new suffix vs root-0 plus 25 cosets of x^10=r covering all 251 coordinates",
        "failed_earlier_coordinates": 251,
        "fails": true,
        "same_bytes_over_337": {
            "found": true,
            "coordinate": over_337.coordinate,
            "value": over_337.value,
            "failed_earlier_coordinates": over_337.failed_before,
            "rule_comparisons": over_337.comparisons
        }
    })
}

fn single_byte_control() -> Value {
    let s = 13usize;
    let new = vec![0u8; s];
    let mut old = Vec::new();
    for j in 0..s {
        let mut bytes = vec![0u8; s];
        bytes[(j + 1) % s] = 1;
        old.push(bytes);
    }
    let mut failed = 0usize;
    let mut found = None;
    for coordinate in 0..s {
        failed += 1;
        let value = new[coordinate];
        if old.iter().all(|candidate| candidate[coordinate] != value) {
            found = Some((coordinate, value));
            break;
        }
    }
    assert!(found.is_none());
    assert_eq!(failed, s);
    let twine = find_rule(&new, &old).expect("polynomial coordinate still separates");
    json!({
        "high_bits": 24,
        "suffix_bytes": s,
        "members": old.len(),
        "coordinate_space": s * 256,
        "choice_bits": bits_needed((s * 256) as u64),
        "failed_earlier_coordinates": failed,
        "fails": true,
        "same_page_over_twine": {
            "found": true,
            "coordinate": twine.coordinate,
            "value": twine.value,
            "failed_earlier_coordinates": twine.failed_before,
            "packed_code": twine.code
        }
    })
}

pub fn verify() -> Value {
    assert!(is_prime(u32::from(Q)));
    let mut geometries = Vec::new();
    for &high_bits in &[16usize, 24, 32, 40] {
        for &ordinal_bytes in &[6usize, 8] {
            let suffix_bytes = (128 - high_bits) / 8;
            let degree = suffix_bytes - 1;
            let slot_bytes = suffix_bytes + ordinal_bytes;
            let capacity = SLOT_AREA_BYTES / slot_bytes;
            let slot_area = capacity * slot_bytes;
            let page_bytes = 8 + slot_area;
            let root_bound = capacity * degree;
            let safe = root_bound < usize::from(Q);
            assert!(slot_area <= SLOT_AREA_BYTES);
            assert!(page_bytes <= PAGE_BYTES);
            assert!(safe, "active geometry exceeds field root bound");
            assert!(capacity <= 255, "byte-shaped occupancy sanity");
            if high_bits == 24 && ordinal_bytes == 8 {
                assert_eq!(capacity, 24);
                assert_eq!(page_bytes, 512);
            }
            geometries.push(json!({
                "high_bits": high_bits,
                "suffix_bytes": suffix_bytes,
                "degree": degree,
                "ordinal_bytes": ordinal_bytes,
                "slot_bytes": slot_bytes,
                "slots": capacity,
                "slot_area_bytes": slot_area,
                "page_bytes": page_bytes,
                "root_bound": root_bound,
                "failed_earlier_coordinate_upper_bound": root_bound,
                "field_headroom": usize::from(Q) - root_bound,
                "safe": safe,
                "smaller_field_251_safe": root_bound < 251,
                "rule_choice_bits": bits_needed(u64::from(Q) * u64::from(Q)),
                "equality_bits": 8 * suffix_bytes,
                "single_byte_bits": bits_needed((suffix_bytes * 256) as u64)
            }));
        }
    }
    let g = primitive_root(u32::from(Q));
    let logs = log_table(u32::from(Q), g);
    let hard24 = hard_disjoint(24, 8, g, &logs);
    let hard26 = hard_disjoint(26, 6, g, &logs);
    let equality_new = vec![0u8; 13];
    let equality_old = [vec![1u8; 13], {
        let mut key = vec![0u8; 13];
        key[12] = 1;
        key
    }];
    assert!(
        equality_old
            .iter()
            .all(|candidate| candidate != &equality_new)
    );
    json!({
        "field": Q,
        "prime": is_prime(u32::from(Q)),
        "alphabet": Q,
        "byte_values": 256,
        "max_suffix_bytes": 14,
        "max_degree": 13,
        "packed_formula": "337*a+value",
        "code_space": u64::from(Q) * u64::from(Q),
        "choice_bits": bits_needed(u64::from(Q) * u64::from(Q)),
        "cited_known_construction": "Kautz & Singleton 1964, Nonrandom Binary Superimposed Codes, DOI 10.1109/TIT.1964.1053689, §III Thm 5 / §V-B q-ary one-hot; known construction, no novelty claim",
        "geometries": geometries,
        "controls": {
            "equality": {
                "full_name_bits": 128,
                "verified_members": equality_old.len(),
                "matches_new_only": true,
                "always_separates_distinct_new": true,
                "note": "exact suffix equality uses 8*s bits (88..112) instead of 17"
            },
            "single_byte": single_byte_control(),
            "smaller_field": small_field_control()
        },
        "hard": [hard24, hard26]
    })
}
