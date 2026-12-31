//! Route-work growth, multi-hop chains and the finite wrong-priority witness.

use super::arena::{Arena, Key, Priority};
use super::math::Q;
use serde_json::{Value, json};

fn poly_add_scaled(base: &[u32], basis: &[u32], scale: u32) -> Vec<u32> {
    let len = base.len().max(basis.len());
    let mut out = vec![0u32; len];
    for (idx, value) in base.iter().enumerate() {
        out[idx] = *value;
    }
    for (idx, value) in basis.iter().enumerate() {
        out[idx] = (out[idx] + scale * value) % u32::from(Q);
    }
    while out.len() > 1 && out.last() == Some(&0) {
        out.pop();
    }
    out
}

fn poly_mul_linear(poly: &[u32], root: u32) -> Vec<u32> {
    let mut out = vec![0u32; poly.len() + 1];
    let q = u32::from(Q);
    for (idx, &coeff) in poly.iter().enumerate() {
        out[idx] = (out[idx] + q - coeff * root % q) % q;
        out[idx + 1] = (out[idx + 1] + coeff) % q;
    }
    out
}

fn to_suffix(poly: &[u32], s: usize) -> Option<Vec<u8>> {
    if poly.len() > s {
        return None;
    }
    let mut bytes = vec![0u8; s];
    for (degree, &coeff) in poly.iter().enumerate() {
        if coeff > 255 {
            return None;
        }
        bytes[s - 1 - degree] = coeff as u8;
    }
    Some(bytes)
}

fn build_chain(s: usize) -> Vec<Vec<u8>> {
    let mut current = vec![0u32];
    let mut basis = vec![1u32];
    let mut chain = Vec::new();
    for k in 1..=s {
        let mut chosen = None;
        for scale in 1..u32::from(Q) {
            let candidate = poly_add_scaled(&current, &basis, scale);
            if let Some(bytes) = to_suffix(&candidate, s) {
                chosen = Some((candidate, bytes, scale));
                break;
            }
        }
        let (next, bytes, _scale) = chosen.expect("byte-encodable chain polynomial");
        current = next;
        chain.push(bytes);
        basis = poly_mul_linear(&basis, (k - 1) as u32);
    }
    chain
}

fn chain_report(s: usize) -> Value {
    let chain = build_chain(s);
    let base = vec![0u8; s];
    let mut arena = Arena::new_base(vec![base.clone()]);
    let mut steps = Vec::new();
    let mut max_rule_checks = 0usize;
    for (idx, key) in chain.iter().enumerate() {
        let k = idx + 1;
        let report = arena.admit_batch(0, std::slice::from_ref(key));
        assert_eq!(report.sources, vec![k - 1]);
        assert_eq!(arena.nodes[k - 1].rules.len(), 1);
        let rule = arena.nodes[k - 1].rules[0];
        assert_eq!(rule.coordinate, (k - 1) as u16);
        let lookup = arena.lookup_from(0, key);
        assert!(lookup.found);
        assert_eq!(lookup.path.len(), k + 1, "path visits one node per hop");
        assert_eq!(lookup.rule_checks, k);
        max_rule_checks = max_rule_checks.max(lookup.rule_checks);
        steps.push(json!({
            "admissions": k,
            "source_node": report.sources[0],
            "target_node": report.target,
            "rule_coordinate": rule.coordinate,
            "rule_value": rule.value,
            "packed_code": rule.code,
            "failed_before": report.failed_before[0],
            "rule_comparisons": report.comparisons[0],
            "path_hops": lookup.path.len() - 1,
            "rule_checks": lookup.rule_checks,
            "found": lookup.found
        }));
    }
    for (idx, key) in chain.iter().enumerate() {
        let lookup = arena.lookup_from(0, key);
        assert!(lookup.found);
        assert_eq!(lookup.path.len(), idx + 2);
    }
    let old = arena.lookup_from(0, &base);
    assert!(old.found);
    assert_eq!(old.path.len(), 1);
    // All s distinct coordinates determine a degree <= s-1 polynomial, so the
    // next key matching every rule must equal the last installed key.
    assert!(arena.contains(chain.last().expect("nonempty chain")));
    json!({
        "suffix_bytes": s,
        "degree": s - 1,
        "distinct_constraint_coordinates": s,
        "limit_if_coordinates_are_distinct": s,
        "max_constructed_hops": steps.len(),
        "max_rule_checks": max_rule_checks,
        "all_chain_members_found": true,
        "intermediate_rule_metadata_granted_resident": true,
        "terminal_pack_reads_granted": 1,
        "note": "distinct coordinates identify the polynomial; mixed packs need not keep coordinates distinct",
        "steps": steps
    })
}

// Two keys per publication. The extra entrance lets the next witness
// arrive without satisfying all the constraints of a different path.
fn alternating(count: usize) -> Value {
    fn pair(at_zero: u8, at_one: u8) -> Key {
        let mut key = vec![0; 13];
        key[11] = at_one.checked_sub(at_zero).unwrap();
        key[12] = at_zero;
        key
    }
    assert!((2..=128).contains(&count) && count.is_multiple_of(2));
    let mut installed = vec![pair(251, 251)];
    let mut arena = Arena::new_base(installed.clone());
    let absent = pair(0, 250);
    let mut checks = 0;
    for i in 1..=count {
        let tag = i as u8;
        let via = 128 + tag / 2;
        let (witness, other, entry) = if i == 1 {
            (pair(0, 0), pair(1, 1), 0)
        } else if i % 2 == 0 {
            (pair(tag - 1, 250), pair(1, via), 1)
        } else {
            (pair(0, via), pair(tag, tag), 0)
        };
        let batch = [witness, other];
        let report = arena.admit_batch(0, &batch);
        assert_eq!(report.sources, [i - 1, entry]);
        assert_eq!(report.target, i);
        let step = arena.nodes[i - 1]
            .rules
            .iter()
            .find(|r| r.matches(&absent))
            .unwrap();
        assert_eq!((step.coordinate, step.target), (((i - 1) % 2) as u16, i));
        installed.extend(batch);
        for member in &installed {
            assert!(arena.lookup_from(0, member).found);
            checks += 1;
        }
        let lookup = arena.lookup_from(0, &absent);
        assert!(!lookup.found);
        assert!(lookup.path.iter().copied().eq(0..=i));
    }
    let miss = arena.lookup_from(0, &absent);
    let end = arena.admit_batch(0, std::slice::from_ref(&absent));
    assert_eq!(end.sources, [count]);
    let hit = arena.lookup_from(0, &absent);
    assert!(hit.found && hit.path.iter().copied().eq(0..=count + 1));
    assert!(installed.iter().all(|key| arena.lookup_from(0, key).found));
    json!({"mixed_packs":count,"suffix_bytes":13,"rules_before":2*count,
        "different_coordinates":2,"miss_hops":miss.path.len()-1,
        "miss_checks":miss.rule_checks,"hit_hops":hit.path.len()-1,
        "members_after":installed.len()+1,"member_probes_before":checks})
}

fn many_diversions(count: usize, s: usize) -> Value {
    assert!(count.is_multiple_of(8) && count <= 248);
    let base = vec![0u8; s];
    let mut arena = Arena::new_base(vec![base]);
    let mut probes = Vec::new();
    let mut batches = 0usize;
    let mut max_pack_members = 0usize;
    let values: Vec<u8> = (1..=count).map(|c| c as u8).collect();
    for batch in values.chunks(8) {
        let keys: Vec<Key> = batch
            .iter()
            .map(|&value| {
                let mut key = vec![0u8; s];
                key[s - 1] = value;
                key
            })
            .collect();
        let report = arena.admit_batch(0, &keys);
        assert!(report.sources.iter().all(|&source| source == 0));
        assert_eq!(report.target, arena.nodes.len() - 1);
        max_pack_members = max_pack_members.max(keys.len());
        probes.push(keys.last().expect("batch key").clone());
        batches += 1;
    }
    let last = probes.last().expect("probes").clone();
    let last_lookup = arena.lookup_from(0, &last);
    assert!(last_lookup.found);
    assert_eq!(last_lookup.path.len(), 2);
    assert_eq!(last_lookup.rule_checks, count);
    let mut absent = vec![0u8; s];
    absent[s - 1] = 255;
    let absent_lookup = arena.lookup_from(0, &absent);
    assert!(!absent_lookup.found);
    assert_eq!(absent_lookup.rule_checks, count);
    for key in probes.iter().take(3) {
        assert!(arena.lookup_from(0, key).found);
    }
    json!({
        "suffix_bytes": s,
        "diversions": count,
        "batches": batches,
        "max_mixed_pack_members": max_pack_members,
        "source_node": 0,
        "base_rules": arena.nodes[0].rules.len(),
        "matched_last_rule": {
            "found": last_lookup.found,
            "path_hops": last_lookup.path.len() - 1,
            "rule_checks": last_lookup.rule_checks
        },
        "absent_no_match": {
            "found": absent_lookup.found,
            "path_hops": absent_lookup.path.len() - 1,
            "rule_checks": absent_lookup.rule_checks
        },
        "terminal_pack_reads_granted": 1,
        "note": "route predicate checks grow with the number of diversions even if only one terminal pack read is granted"
    })
}

fn wrong_priority() -> Value {
    let m = vec![0u8, 0];
    let x1 = vec![0u8, 1];
    let x2 = vec![1u8, 0];
    let mut arena = Arena::new_base(vec![m.clone()]);
    let first = arena.admit_batch(0, std::slice::from_ref(&x1));
    let second = arena.admit_batch(0, std::slice::from_ref(&x2));
    assert_eq!(first.sources, vec![0]);
    assert_eq!(second.sources, vec![0]);
    assert_eq!(arena.nodes[0].rules.len(), 2);
    let r1 = arena.nodes[0].rules[0];
    let r2 = arena.nodes[0].rules[1];
    assert_eq!((r1.coordinate, r1.value), (0, 1));
    assert_eq!((r2.coordinate, r2.value), (1, 1));
    assert!(
        r1.matches(&x1) && r2.matches(&x1),
        "nonmember may match both"
    );
    assert!(!r1.matches(&m) && !r2.matches(&m));
    assert!(!r1.matches(&x2));
    let oldest = arena.lookup_with(0, &x1, Priority::OldestFirst);
    let newest = arena.lookup_with(0, &x1, Priority::NewestFirst);
    assert!(oldest.found && oldest.stop == 1);
    assert!(!newest.found && newest.stop == 2);
    for key in [&m, &x1, &x2] {
        assert!(arena.lookup_from(0, key).found);
        assert!(arena.lookup_with(0, key, Priority::NewestFirst).found || key == &x1);
    }
    json!({
        "suffix_bytes": 2,
        "base_members": [m],
        "admissions": [x1, x2],
        "rules": [
            {"coordinate": r1.coordinate, "value": r1.value, "code": r1.code, "target": r1.target},
            {"coordinate": r2.coordinate, "value": r2.value, "code": r2.code, "target": r2.target}
        ],
        "nonmember_matches_both": true,
        "oldest_first": {
            "found": oldest.found,
            "stop": oldest.stop,
            "path": oldest.path,
            "rule_checks": oldest.rule_checks
        },
        "newest_first": {
            "found": newest.found,
            "stop": newest.stop,
            "path": newest.path,
            "rule_checks": newest.rule_checks
        },
        "failing_neighbour": "x1 routes to N1 under oldest-first and is lost to N2 under newest-first"
    })
}

pub fn verify() -> Value {
    json!({
        "chains": [chain_report(14), chain_report(13)],
        "merged_paths": [alternating(16),alternating(32),alternating(128)],
        "many_diversions": [many_diversions(8, 13), many_diversions(32, 13), many_diversions(128, 13)],
        "wrong_priority": wrong_priority()
    })
}
