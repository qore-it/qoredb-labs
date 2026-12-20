use super::*;
use std::collections::BTreeMap;

fn fp(term: &str) -> u16 {
    let digest = Sha256::digest(term.to_ascii_lowercase().as_bytes());
    u16::from_be_bytes([digest[0], digest[1]])
}

fn distinct_at(documents: &[String], width: u8) -> usize {
    let mut values: Vec<u16> = documents
        .iter()
        .map(|term| fp(term) >> (16 - width))
        .collect();
    values.sort();
    values.dedup();
    values.len()
}

fn packed(width: usize, count: usize) -> usize {
    (width * count).div_ceil(8)
}

fn headers(bytes: &[u8]) -> Vec<(u8, u16)> {
    let mut out = Vec::new();
    let mut position = 0;
    for _ in 0..8 {
        let width = bytes[position];
        let count = u16::from_be_bytes([bytes[position + 1], bytes[position + 2]]);
        position += 3;
        out.push((width, count));
        position += packed(usize::from(width), usize::from(count));
    }
    assert_eq!(position, bytes.len());
    out
}

fn collision(width: u8) -> (String, String) {
    let mut seen = BTreeMap::new();
    for n in 0u32..1_000_000 {
        let term = format!("collide-{n}");
        let value = fp(&term) >> (16 - width);
        if let Some(previous) = seen.insert(value, term.clone())
            && fp(&previous) != fp(&term)
        {
            return (previous, term);
        }
    }
    panic!("no collision at width {width}");
}

fn absent(existing: &[String]) -> String {
    let present: BTreeSet<u16> = existing.iter().map(|term| fp(term)).collect();
    (0u32..)
        .map(|n| format!("absent-{n}"))
        .find(|term| !present.contains(&fp(term)))
        .expect("absent term")
}

fn sample_documents() -> [Vec<String>; 8] {
    std::array::from_fn(|i| {
        if i == 4 {
            return Vec::new();
        }
        (0..(i * 17 + 3)).map(|j| format!("term-{i}-{j}")).collect()
    })
}

fn tokens_distinct(width: u8, desired: usize) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for n in 0u32.. {
        let term = format!("cap-{width}-{n}");
        if seen.insert(fp(&term) >> (16 - width)) {
            out.push(term);
            if out.len() == desired {
                return out;
            }
        }
    }
    unreachable!()
}

fn independent_choice(documents: &[Vec<String>; 8], costs: [usize; 8]) -> [u8; 8] {
    let mut options: [Vec<(u8, usize, u128)>; 8] = std::array::from_fn(|_| Vec::new());
    for i in 0..8 {
        if documents[i].is_empty() {
            options[i].push((0, 0, 0));
            continue;
        }
        let cost = costs[i] as u128;
        options[i].push((0, 0, cost * 65_536));
        for width in [8u8, 12, 16] {
            let count = distinct_at(&documents[i], width);
            let bytes = (count * usize::from(width)).div_ceil(8);
            let factor = 1u128 << (16 - u32::from(width));
            options[i].push((width, bytes, cost * count as u128 * factor));
        }
    }
    fn go(
        i: usize,
        options: &[Vec<(u8, usize, u128)>; 8],
        bytes: usize,
        cost: u128,
        widths: &mut [u8; 8],
        best: &mut Option<(u128, usize, [u8; 8])>,
    ) {
        if i == 8 {
            let candidate = (cost, bytes, *widths);
            if best.as_ref().is_none_or(|current| candidate < *current) {
                *best = Some(candidate);
            }
            return;
        }
        for &(width, size, charge) in &options[i] {
            let next = bytes + size;
            if next > 1536 {
                continue;
            }
            widths[i] = width;
            go(i + 1, options, next, cost + charge, widths, best);
        }
    }
    let mut widths = [0u8; 8];
    let mut best = None;
    go(0, &options, 0, 0, &mut widths, &mut best);
    best.expect("feasible").2
}

#[test]
fn policy_codes_and_serde_names() {
    for (policy, code, name) in [
        (Policy::Scan, 0, "scan"),
        (Policy::Eight, 8, "eight"),
        (Policy::Twelve, 12, "twelve"),
        (Policy::Sixteen, 16, "sixteen"),
        (Policy::Adaptive, 255, "adaptive"),
    ] {
        assert_eq!(policy.code(), code);
        assert_eq!(
            serde_json::to_string(&policy).unwrap(),
            format!("\"{name}\"")
        );
        assert_eq!(
            serde_json::from_str::<Policy>(&format!("\"{name}\"")).unwrap(),
            policy
        );
    }
}

#[test]
fn twelve_bit_packing_is_msb_first_and_zero_padded() {
    assert_eq!(
        pack(&[0x012, 0x345, 0x678], 12),
        vec![0x01, 0x23, 0x45, 0x67, 0x80]
    );
    assert_eq!(pack(&[0xfff, 0x000], 12), vec![0xff, 0xf0, 0x00]);
    assert_eq!(pack(&[0x80], 8), vec![0x80]);
    assert_eq!(pack(&[0x1234], 16), vec![0x12, 0x34]);
}

#[test]
fn bytes_frame_eight_groups_and_odd_twelve_bit_group() {
    let mut documents: [Vec<String>; 8] = std::array::from_fn(|_| Vec::new());
    let terms = vec!["alpha".to_string(), "beta".to_string(), "gamma".to_string()];
    documents[2] = terms.clone();
    let filter = Filter::build(Policy::Twelve, &documents, [0; 8]).unwrap();
    assert_eq!(filter.widths(), [0, 0, 12, 0, 0, 0, 0, 0]);
    let mut values: Vec<u16> = terms.iter().map(|term| fp(term) >> 4).collect();
    values.sort();
    values.dedup();
    assert_eq!(values.len(), 3);
    let mut expected = Vec::new();
    for i in 0..8 {
        if i == 2 {
            expected.push(12);
            expected.extend_from_slice(&3u16.to_be_bytes());
            expected.extend_from_slice(&pack(&values, 12));
        } else {
            expected.extend_from_slice(&[0, 0, 0]);
        }
    }
    assert_eq!(filter.bytes(), expected);
    assert_eq!(filter.bytes().len(), 24 + 5);
}

#[test]
fn hard_collisions_are_deduplicated_and_never_negative() {
    for (policy, width) in [(Policy::Eight, 8u8), (Policy::Twelve, 12)] {
        let (first, second) = collision(width);
        let mut documents: [Vec<String>; 8] = std::array::from_fn(|_| Vec::new());
        documents[0] = vec![first.clone(), second.clone()];
        documents[1] = vec![first.clone()];
        let filter = Filter::build(policy, &documents, [1; 8]).unwrap();
        let bytes = filter.bytes();
        assert_eq!(bytes[0], width);
        assert_eq!(u16::from_be_bytes([bytes[1], bytes[2]]), 1);
        assert!(filter.may_match(0, std::slice::from_ref(&first)).unwrap());
        assert!(filter.may_match(0, std::slice::from_ref(&second)).unwrap());
        assert!(
            filter
                .may_match(0, &[first.clone(), second.clone()])
                .unwrap()
        );
        assert!(filter.may_match(1, std::slice::from_ref(&first)).unwrap());
        assert!(filter.may_match(1, std::slice::from_ref(&second)).unwrap());
        let missing = absent(&documents[0]);
        assert!(!filter.may_match(0, std::slice::from_ref(&missing)).unwrap());
        assert!(!filter.may_match(0, &[first.clone(), missing]).unwrap());
    }
}

#[test]
fn no_false_negative_across_modes_and_bad_index() {
    let documents = sample_documents();
    let costs = [11, 2, 33, 5, 7, 13, 17, 19];
    for policy in [
        Policy::Scan,
        Policy::Eight,
        Policy::Twelve,
        Policy::Sixteen,
        Policy::Adaptive,
    ] {
        let filter = Filter::build(policy, &documents, costs).unwrap();
        let bytes = filter.bytes();
        if policy == Policy::Scan {
            assert_eq!(bytes, vec![0; 24]);
            assert_eq!(filter.widths(), [0; 8]);
        } else {
            assert!(
                bytes.len()
                    <= 24
                        + match policy {
                            Policy::Eight => 1024,
                            Policy::Twelve | Policy::Adaptive => 1536,
                            Policy::Sixteen => 2048,
                            Policy::Scan => 0,
                        }
            );
        }
        let parsed = headers(&bytes);
        for i in 0..8 {
            assert_eq!(parsed[i].0, filter.widths()[i]);
            if filter.widths()[i] == 0 {
                assert_eq!(parsed[i].1, 0);
            } else {
                assert_eq!(
                    parsed[i].1 as usize,
                    distinct_at(&documents[i], filter.widths()[i])
                );
            }
            assert!(filter.may_match(i, &[]).unwrap());
            if !documents[i].is_empty() {
                for term in &documents[i] {
                    assert!(filter.may_match(i, std::slice::from_ref(term)).unwrap());
                }
                assert!(filter.may_match(i, &documents[i]).unwrap());
            }
            if policy == Policy::Scan {
                assert!(filter.may_match(i, &["no-such-term".into()]).unwrap());
            }
            assert_eq!(filter.may_match(8, &[]), Err(Failure::Invalid));
        }
        assert_eq!(filter.may_match(usize::MAX, &[]), Err(Failure::Invalid));
    }
}

#[test]
fn conjunction_and_collision_free_absence() {
    let mut documents: [Vec<String>; 8] = std::array::from_fn(|_| Vec::new());
    documents[0] = vec!["red".into(), "ash".into()];
    let filter = Filter::build(Policy::Sixteen, &documents, [1; 8]).unwrap();
    assert!(filter.may_match(0, &["red".into(), "ash".into()]).unwrap());
    assert!(filter.may_match(0, &["ash".into(), "red".into()]).unwrap());
    let missing = absent(&documents[0]);
    assert!(!filter.may_match(0, &["red".into(), missing]).unwrap());
}

#[test]
fn empty_corpus_and_empty_groups_are_not_scan() {
    let documents: [Vec<String>; 8] = std::array::from_fn(|_| Vec::new());
    for policy in [
        Policy::Scan,
        Policy::Eight,
        Policy::Twelve,
        Policy::Sixteen,
        Policy::Adaptive,
    ] {
        let filter = Filter::build(policy, &documents, [5; 8]).unwrap();
        assert_eq!(filter.bytes(), vec![0; 24]);
        assert_eq!(filter.widths(), [0; 8]);
        for i in 0..8 {
            assert!(filter.may_match(i, &[]).unwrap());
            assert_eq!(
                filter.may_match(i, &["absent".into()]).unwrap(),
                policy == Policy::Scan
            );
        }
    }
    let mut documents: [Vec<String>; 8] = std::array::from_fn(|_| Vec::new());
    documents[3] = vec!["present".into()];
    let filter = Filter::build(Policy::Eight, &documents, [1; 8]).unwrap();
    assert_eq!(filter.widths(), [0, 0, 0, 8, 0, 0, 0, 0]);
    assert!(!filter.may_match(0, &["present".into()]).unwrap());
    assert!(filter.may_match(3, &["present".into()]).unwrap());
    let adaptive = Filter::build(Policy::Adaptive, &documents, [1; 8]).unwrap();
    assert_eq!(adaptive.widths(), [0, 0, 0, 16, 0, 0, 0, 0]);
    assert!(!adaptive.may_match(0, &["present".into()]).unwrap());
}

#[test]
fn fixed_caps_exclude_headers_and_boundaries() {
    let mut documents: [Vec<String>; 8] = std::array::from_fn(|_| Vec::new());
    documents[0] = tokens_distinct(12, 1024);
    let filter = Filter::build(Policy::Twelve, &documents, [1; 8]).unwrap();
    assert_eq!(filter.bytes().len(), 24 + 1536);
    documents[0] = tokens_distinct(12, 1025);
    assert!(matches!(
        Filter::build(Policy::Twelve, &documents, [1; 8]),
        Err(Failure::Limit)
    ));

    let mut documents: [Vec<String>; 8] = std::array::from_fn(|_| Vec::new());
    documents[0] = tokens_distinct(16, 1024);
    let filter = Filter::build(Policy::Sixteen, &documents, [1; 8]).unwrap();
    assert_eq!(filter.bytes().len(), 24 + 2048);
    documents[0] = tokens_distinct(16, 1025);
    assert!(matches!(
        Filter::build(Policy::Sixteen, &documents, [1; 8]),
        Err(Failure::Limit)
    ));

    let mut documents: [Vec<String>; 8] = std::array::from_fn(|_| Vec::new());
    for document in documents.iter_mut().take(4) {
        *document = tokens_distinct(8, 256);
    }
    let filter = Filter::build(Policy::Eight, &documents, [1; 8]).unwrap();
    assert_eq!(filter.bytes().len(), 24 + 1024);
    documents[4] = tokens_distinct(8, 256);
    assert!(matches!(
        Filter::build(Policy::Eight, &documents, [1; 8]),
        Err(Failure::Limit)
    ));

    let mut documents: [Vec<String>; 8] = std::array::from_fn(|_| Vec::new());
    let huge = "x".repeat(10_000);
    documents[0] = vec![huge.clone(), "short".into(), "short".into()];
    let scan = Filter::build(Policy::Scan, &documents, [1; 8]).unwrap();
    assert_eq!(scan.bytes(), vec![0; 24]);
    let sixteen = Filter::build(Policy::Sixteen, &documents, [1; 8]).unwrap();
    assert!(sixteen.may_match(0, std::slice::from_ref(&huge)).unwrap());
    assert!(sixteen.may_match(0, &["short".into()]).unwrap());
}

#[test]
fn adaptive_matches_independent_optimum() {
    let counts = [0usize, 9, 45, 130, 260, 7, 400, 2];
    let costs = [17, 1, 100, 5, 3, 1000, 2, 8];
    let documents: [Vec<String>; 8] =
        std::array::from_fn(|i| (0..counts[i]).map(|j| format!("opt-{i}-{j}")).collect());
    let filter = Filter::build(Policy::Adaptive, &documents, costs).unwrap();
    assert_eq!(filter.widths(), independent_choice(&documents, costs));
    assert!(filter.bytes().len() <= 24 + 1536);
    for (i, document) in documents.iter().enumerate() {
        assert!(filter.may_match(i, document).unwrap());
    }
}

#[test]
fn adaptive_zero_cost_prefers_minimum_packed_bytes() {
    let mut documents: [Vec<String>; 8] = std::array::from_fn(|_| Vec::new());
    documents[0] = vec!["alpha".into()];
    let filter = Filter::build(Policy::Adaptive, &documents, [0; 8]).unwrap();
    assert_eq!(filter.widths(), [0; 8]);
    assert_eq!(filter.bytes(), vec![0; 24]);
    assert!(filter.may_match(0, &["alpha".into()]).unwrap());
    assert!(filter.may_match(0, &["absent".into()]).unwrap());
}

#[test]
fn adaptive_tie_uses_lexicographically_smallest_widths() {
    let mut terms: Vec<String> = Vec::new();
    let mut chosen = None;
    for n in 0u32..600 {
        terms.push(format!("lex-{n}"));
        let d16 = distinct_at(&terms, 16);
        let d12 = distinct_at(&terms, 12);
        let d8 = distinct_at(&terms, 8);
        let b16 = packed(16, d16);
        let b12 = packed(12, d12);
        if 2 * b16 > 1536
            && b12 + b16 <= 1536
            && 2 * b12 <= 1536
            && d16 > 384
            && d16 < 16 * d12
            && 16 * d12 < 256 * d8
            && 16 * d12 < 65_536
        {
            chosen = Some(terms.clone());
            break;
        }
    }
    let terms = chosen.expect("suitable tie fixture");
    let mut documents: [Vec<String>; 8] = std::array::from_fn(|_| Vec::new());
    documents[0] = terms.clone();
    documents[1] = terms;
    let filter = Filter::build(Policy::Adaptive, &documents, [1; 8]).unwrap();
    assert_eq!(filter.widths(), [12, 16, 0, 0, 0, 0, 0, 0]);
}
