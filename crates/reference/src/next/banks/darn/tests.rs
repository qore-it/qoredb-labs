use super::*;
use std::ops::Range;

mod histories;

const HEADER: usize = 64;
const STRIPE: usize = 64;
const SECTOR: usize = 512;
const LAST: usize = 223;
const MAX_FRAME: usize = crate::next::INDEX_BANK_BYTES as usize;

fn bit(mask: &Mask, index: usize) -> bool {
    assert!(index < 224);
    (mask[index / 8] >> (index % 8)) & 1 != 0
}

fn mask_of(indices: &[usize]) -> Mask {
    let mut mask = [0u8; 28];
    for &index in indices {
        assert!(index < 224);
        mask[index / 8] |= 1u8 << (index % 8);
    }
    mask
}

fn zero() -> Mask {
    [0u8; 28]
}

#[test]
fn refuse_missing_or_noncanonical_change_maps() {
    for length in 0..=28 {
        assert!(parse(&vec![0; length]).is_err());
    }
    let mut raw = vec![0; 29];
    raw[0] = 1;
    assert_eq!(parse(&raw).unwrap().0, mask_of(&[0]));
    raw[0] = 3;
    assert!(parse(&raw).is_err());
    raw[0] = 1;
    raw[27] = 128;
    assert!(parse(&raw).is_err());
}

fn model_delta(old: &[u8], new: &[u8]) -> Mask {
    let mut mask = [0u8; 28];
    for (i, &byte) in new.iter().enumerate() {
        if i >= old.len() || old[i] != byte {
            let stripe = (i / STRIPE).min(LAST);
            mask[stripe / 8] |= 1u8 << (stripe % 8);
        }
    }
    mask
}

fn frame(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag; HEADER];
    out.extend_from_slice(body);
    out
}

fn assert_delta(old: &[u8], new: &[u8]) -> Mask {
    let mask = delta(old, new);
    assert_eq!(mask, model_delta(old, new), "delta mismatch");
    for (i, &byte) in new.iter().enumerate() {
        let stripe = (i / STRIPE).min(LAST);
        if !bit(&mask, stripe) {
            assert!(i < old.len() && old[i] == byte, "unmarked byte {i}");
        }
    }
    mask
}

fn check_ranges(what: &str, required: &[bool], len: usize, ranges: &[Range<usize>]) {
    let mut prev_end = 0;
    let mut prev_sector = None;
    for range in ranges {
        assert!(
            range.start < range.end,
            "{what}: empty or reversed {range:?}"
        );
        assert!(range.end <= len, "{what}: out of bounds {range:?}");
        assert!(
            range.start >= prev_end,
            "{what}: unordered or overlapping {range:?} after {prev_end}"
        );
        prev_end = range.end;
        let first = range.start / SECTOR;
        let last = (range.end - 1) / SECTOR;
        if let Some(previous) = prev_sector {
            assert!(
                previous < first,
                "{what}: shared rounded sector in {range:?}"
            );
        }
        prev_sector = Some(last);
        for sector in first..=last {
            let start = sector * SECTOR;
            let end = ((sector + 1) * SECTOR).min(len);
            assert!(
                required[start..end].iter().any(|&value| value),
                "{what}: unnecessary sector {sector} in {range:?}"
            );
        }
    }
    let mut cursor = 0;
    for (i, &needed) in required.iter().enumerate() {
        if !needed {
            continue;
        }
        while cursor < ranges.len() && ranges[cursor].end <= i {
            cursor += 1;
        }
        assert!(
            cursor < ranges.len() && ranges[cursor].start <= i,
            "{what}: missing required byte {i} in {ranges:?}"
        );
    }
}

fn assert_predicted(previous: &Mask, current: &Mask, frame_len: usize, ranges: &[Range<usize>]) {
    let mut required = vec![false; frame_len];
    for value in required.iter_mut().take(HEADER.min(frame_len)) {
        *value = true;
    }
    let body_len = frame_len.saturating_sub(HEADER);
    for stripe in 0..224 {
        if !(bit(previous, stripe) || bit(current, stripe)) {
            continue;
        }
        let start = stripe * STRIPE;
        if start >= body_len {
            continue;
        }
        let end = if stripe == LAST {
            body_len
        } else {
            ((stripe + 1) * STRIPE).min(body_len)
        };
        for value in &mut required[HEADER + start..HEADER + end] {
            *value = true;
        }
    }
    check_ranges("predicted", &required, frame_len, ranges);
}

fn apply_ranges(base: &mut [u8], new: &[u8], ranges: &[Range<usize>]) {
    for range in ranges {
        base[range.clone()].copy_from_slice(&new[range.clone()]);
    }
}

fn assert_compared(old: &[u8], new: &[u8]) -> Vec<Range<usize>> {
    assert_eq!(old.len(), new.len());
    let ranges = compared(old, new);
    let required: Vec<bool> = old.iter().zip(new).map(|(a, b)| a != b).collect();
    check_ranges("compared", &required, new.len(), &ranges);
    let mut rebuilt = old.to_vec();
    apply_ranges(&mut rebuilt, new, &ranges);
    assert_eq!(rebuilt, new, "compared ranges do not reconstruct");
    ranges
}

#[test]
fn mask_boundaries_growth_shrink_and_max_page() {
    let mut delta_cases = 0;
    for stripe in [0, 1, 7, 8, 15, 16, 63, 64, 127, 128, 215, 216, 222, 223] {
        let len = 224 * STRIPE;
        let old = vec![0u8; len];
        let mut new = old.clone();
        new[stripe * STRIPE] = 1;
        let mask = assert_delta(&old, &new);
        assert_eq!(mask, mask_of(&[stripe]), "stripe {stripe}");
        assert!(bit(&mask, stripe));
        delta_cases += 1;
    }
    let max_body = MAX_FRAME - HEADER;
    let mut old = vec![0u8; max_body];
    let mut new = old.clone();
    new[max_body - 1] = 1;
    let last = assert_delta(&old, &new);
    assert_eq!(last, mask_of(&[LAST]));
    let ranges = predicted(&zero(), &last, MAX_FRAME);
    assert_predicted(&zero(), &last, MAX_FRAME, &ranges);
    assert!(ranges.iter().any(|r| r.start <= 14336 && 14336 < r.end));
    assert!(ranges.iter().any(|r| r.end == MAX_FRAME));
    assert!(ranges.iter().all(|r| r.end <= MAX_FRAME));
    delta_cases += 1;

    old = vec![0u8; 223 * STRIPE];
    new = vec![0u8; max_body];
    assert_eq!(assert_delta(&old, &new), mask_of(&[LAST]));
    old = vec![0u8; max_body];
    old[max_body - 1] = 9;
    new = vec![0u8; 223 * STRIPE];
    assert_eq!(assert_delta(&old, &new), zero());
    delta_cases += 2;

    assert_eq!(assert_delta(&[], &[0u8; 128]), mask_of(&[0, 1]));
    assert_eq!(assert_delta(&[0u8; 128], &[]), zero());
    assert_eq!(assert_delta(&[0u8; 130], &[0u8; 131]), mask_of(&[2]));
    assert_eq!(assert_delta(&[0u8; 128], &[0u8; 129]), mask_of(&[2]));
    assert_eq!(assert_delta(&[0u8; 129], &[0u8; 129]), zero());
    let mut old = vec![0u8; 130];
    old[128] = 9;
    old[129] = 8;
    assert_eq!(assert_delta(&old, &[0u8; 128]), zero());
    let mut new = vec![0u8; 128];
    new[100] = 7;
    assert_eq!(assert_delta(&[0u8; 130], &new), mask_of(&[1]));
    let mut old = vec![1u8; 100];
    let mut new = old.clone();
    old[99] = 5;
    new.extend_from_slice(&[2u8; 30]);
    assert_eq!(assert_delta(&old, &new), mask_of(&[1, 2]));
    delta_cases += 8;

    let stale = mask_of(&[LAST]);
    let ranges = predicted(&stale, &zero(), 128);
    assert_predicted(&stale, &zero(), 128, &ranges);
    assert!(ranges.iter().all(|r| r.end <= 128));
    println!(
        "darn tests: mask_boundaries delta_cases={delta_cases} max_frame={MAX_FRAME} max_body={max_body}"
    );
}

#[test]
fn predicted_merging_rounding_and_bounds() {
    let mut predicted_cases = 0;
    let cases = [
        (zero(), zero(), 64usize),
        (zero(), mask_of(&[0]), 192),
        (mask_of(&[0]), zero(), 192),
        (zero(), mask_of(&[2]), 200),
        (zero(), mask_of(&[0, 2]), 512),
        (mask_of(&[0]), mask_of(&[0, 2]), 512),
        (mask_of(&[0]), mask_of(&[16]), 2048),
        (zero(), mask_of(&[0, 16]), 2048),
        (mask_of(&[7]), zero(), 1024),
        (mask_of(&[LAST]), zero(), MAX_FRAME),
        (zero(), mask_of(&[LAST]), MAX_FRAME),
        (mask_of(&[223, 7]), mask_of(&[0]), MAX_FRAME),
    ];
    for (previous, current, len) in cases {
        let ranges = predicted(&previous, &current, len);
        assert_predicted(&previous, &current, len, &ranges);
        predicted_cases += 1;
    }

    let ranges = predicted(&zero(), &mask_of(&[0]), 192);
    assert_eq!(ranges.len(), 1);
    assert!(ranges[0].start == 0 && ranges[0].end >= 128);

    let ranges = predicted(&zero(), &mask_of(&[0, 2]), 512);
    assert_eq!(ranges.len(), 1);
    assert!(ranges[0].start == 0 && ranges[0].end >= 256);

    let ranges = predicted(&mask_of(&[0]), &mask_of(&[16]), 2048);
    assert!(ranges.len() >= 2);
    assert!(ranges.iter().all(|r| !(r.start <= 700 && 700 < r.end)));
    assert!(ranges.iter().any(|r| r.start <= 1088 && 1088 < r.end));
    assert!(ranges.iter().any(|r| r.start <= 64 && 64 < r.end));
    assert!(
        ranges
            .iter()
            .find(|r| r.start <= 1088 && 1088 < r.end)
            .unwrap()
            .start
            >= 1024
    );

    let ranges = predicted(&zero(), &mask_of(&[LAST]), MAX_FRAME);
    let tail = ranges
        .iter()
        .find(|r| r.start <= 14336 && 14336 < r.end)
        .unwrap();
    assert_eq!(tail.start, 28 * SECTOR);
    assert_eq!(tail.end, MAX_FRAME);
    assert!(ranges.iter().all(|r| !(r.start <= 700 && 700 < r.end)));
    println!("darn tests: predicted_cases={predicted_cases}");
}

#[test]
fn compared_same_length_full_frame_and_sectors() {
    let mut compared_cases = 0;
    let a = frame(1, &vec![7u8; 400]);
    assert!(assert_compared(&a, &a).is_empty());
    compared_cases += 1;

    let mut len = 1024;
    let old = vec![0u8; len];
    let mut new = old.clone();
    new[0] = 1;
    let ranges = assert_compared(&old, &new);
    assert!(ranges.iter().any(|r| r.contains(&0)));
    assert!(ranges.iter().all(|r| r.end <= SECTOR));
    compared_cases += 1;

    new = old.clone();
    new[0] = 1;
    new[100] = 2;
    let ranges = assert_compared(&old, &new);
    assert_eq!(ranges.len(), 1);
    assert!(ranges[0].start == 0 && ranges[0].end >= 101);
    compared_cases += 1;

    len = 2048;
    let old = vec![0u8; len];
    let mut new = old.clone();
    new[0] = 1;
    new[1100] = 2;
    let ranges = assert_compared(&old, &new);
    assert!(ranges.len() >= 2);
    assert!(ranges.iter().all(|r| !(r.start <= 700 && 700 < r.end)));
    assert!(ranges.iter().any(|r| r.contains(&0)));
    assert!(ranges.iter().any(|r| r.start <= 1100 && 1100 < r.end));
    compared_cases += 1;

    new = old.clone();
    for (i, byte) in new.iter_mut().enumerate() {
        *byte = (i % 251) as u8;
    }
    let ranges = assert_compared(&old, &new);
    assert!(!ranges.is_empty());
    compared_cases += 1;

    let old = vec![0u8; MAX_FRAME];
    let mut new = old.clone();
    new[MAX_FRAME - 1] = 1;
    let ranges = assert_compared(&old, &new);
    assert_eq!(ranges.len(), 1);
    assert!(ranges[0].start >= 143 * SECTOR);
    assert_eq!(ranges[0].end, MAX_FRAME);
    compared_cases += 1;

    new = old.clone();
    new[511] = 1;
    new[512] = 2;
    let ranges = assert_compared(&old, &new);
    assert!(ranges.iter().any(|r| r.start <= 511 && 511 < r.end));
    assert!(ranges.iter().any(|r| r.start <= 512 && 512 < r.end));
    compared_cases += 1;

    new = old.clone();
    new[0] = 1;
    let ranges = assert_compared(&old, &new);
    assert!(ranges.iter().all(|r| r.end <= SECTOR));
    compared_cases += 1;
    println!("darn tests: compared_cases={compared_cases}");
}

#[test]
fn preceding_mask_and_page_age_counterexamples() {
    let body = vec![0u8; 1152];
    let g0 = frame(0, &body);
    let mut one = body.clone();
    one[640] = 1;
    let g1 = frame(1, &one);
    let mut two = one.clone();
    two[1024] = 2;
    let g2 = frame(2, &two);

    let previous = assert_delta(&g0[HEADER..], &g1[HEADER..]);
    assert_eq!(previous, mask_of(&[10]));
    let current = assert_delta(&g1[HEADER..], &g2[HEADER..]);
    assert_eq!(current, mask_of(&[16]));

    let both = predicted(&previous, &current, g2.len());
    assert_predicted(&previous, &current, g2.len(), &both);
    let mut good = g0.clone();
    apply_ranges(&mut good, &g2, &both);
    assert_eq!(good, g2);
    assert!(assert_compared(&good, &g2).is_empty());

    let dropped = predicted(&zero(), &current, g2.len());
    assert_predicted(&zero(), &current, g2.len(), &dropped);
    let mut bad = g0.clone();
    apply_ranges(&mut bad, &g2, &dropped);
    assert_ne!(bad, g2);
    let diff = assert_compared(&bad, &g2);
    assert!(diff.iter().any(|r| r.start <= 704 && 704 < r.end));

    let unchanged = predicted(&previous, &zero(), g1.len());
    assert_predicted(&previous, &zero(), g1.len(), &unchanged);
    let mut repaired = g0.clone();
    apply_ranges(&mut repaired, &g1, &unchanged);
    assert_eq!(repaired, g1);
    assert!(assert_compared(&repaired, &g1).is_empty());
    let no_prev = predicted(&zero(), &zero(), g1.len());
    let mut stale = g0.clone();
    apply_ranges(&mut stale, &g1, &no_prev);
    assert_ne!(stale, g1);
    let diff = assert_compared(&stale, &g1);
    assert!(diff.iter().any(|r| r.start <= 704 && 704 < r.end));

    let a0 = frame(10, &body);
    let mut a_one = body.clone();
    a_one[640] = 1;
    let a1 = frame(11, &a_one);
    let mut a_two = a_one.clone();
    a_two[1024] = 2;
    let a2 = frame(12, &a_two);
    let a_previous = assert_delta(&a0[HEADER..], &a1[HEADER..]);
    let a_current = assert_delta(&a1[HEADER..], &a2[HEADER..]);

    let b0 = frame(20, &body);
    let mut b_one = body.clone();
    b_one[1088] = 3;
    let b1 = frame(21, &b_one);
    let global_last = assert_delta(&b0[HEADER..], &b1[HEADER..]);
    assert_eq!(global_last, mask_of(&[17]));
    let mut b_bank = b0.clone();
    let b_prev = assert_delta(&b0[HEADER..], &b1[HEADER..]);
    let b_ranges = predicted(&b_prev, &global_last, b1.len());
    apply_ranges(&mut b_bank, &b1, &b_ranges);
    assert_eq!(b_bank, b1);

    let aged = predicted(&a_previous, &a_current, a2.len());
    assert_predicted(&a_previous, &a_current, a2.len(), &aged);
    let mut aged_ok = a0.clone();
    apply_ranges(&mut aged_ok, &a2, &aged);
    assert_eq!(aged_ok, a2);
    let global = predicted(&global_last, &a_current, a2.len());
    assert_predicted(&global_last, &a_current, a2.len(), &global);
    let mut aged_bad = a0.clone();
    apply_ranges(&mut aged_bad, &a2, &global);
    assert_ne!(aged_bad, a2);
    let diff = assert_compared(&aged_bad, &a2);
    assert!(diff.iter().any(|r| r.start <= 704 && 704 < r.end));

    println!("darn tests: explicit_counterexamples=4 dropping_previous=2 page_age=1 unchanged=1");
}
