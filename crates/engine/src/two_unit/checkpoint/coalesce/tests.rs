use crate::Error;

use super::super::MAX_IMAGE_BYTES;
use super::super::image::Change;
use super::coalesce;

/// Matches `image::PAGE_BYTES`; the cross-page cases depend on it.
const PAGE: usize = 4096;

fn resize(len: usize) -> Change {
    Change::Resize(len as u64)
}

fn write(offset: usize, bytes: Vec<u8>) -> Change {
    Change::Write {
        offset: offset as u64,
        bytes,
    }
}

fn pattern(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|index| seed.wrapping_add((index % 251) as u8).wrapping_mul(17))
        .collect()
}

/// Independent logical-image model: shrinking truncates, growth and writes
/// beyond the end expose zeros, later writes win, and the base keeps every
/// position that is never written or truncated.
fn replay(base: &[u8], changes: &[Change]) -> Vec<u8> {
    let mut image = base.to_vec();
    for change in changes {
        match change {
            Change::Resize(len) => image.resize(*len as usize, 0),
            Change::Write { offset, bytes } => {
                let offset = *offset as usize;
                let end = offset + bytes.len();
                if image.len() < end {
                    image.resize(end, 0);
                }
                image[offset..end].copy_from_slice(bytes);
            }
        }
    }
    image
}

fn write_len(change: &Change) -> usize {
    match change {
        Change::Write { bytes, .. } => bytes.len(),
        Change::Resize(_) => 0,
    }
}

fn assert_shape(changes: &[Change]) {
    let resizes: Vec<usize> = changes
        .iter()
        .enumerate()
        .filter(|(_, change)| matches!(change, Change::Resize(_)))
        .map(|(index, _)| index)
        .collect();
    assert!(resizes.len() <= 2, "too many resizes: {changes:#?}");
    for &index in &resizes {
        assert!(
            index == 0 || index + 1 == changes.len(),
            "resize inside the record: {changes:#?}"
        );
    }

    let mut previous_end = 0;
    let mut seen = false;
    for change in changes {
        let Change::Write { offset, bytes } = change else {
            continue;
        };
        assert!(!bytes.is_empty(), "empty write survived: {changes:#?}");
        if seen {
            assert!(
                previous_end < *offset,
                "writes are not merged and ordered: {changes:#?}"
            );
        }
        seen = true;
        previous_end = offset + bytes.len() as u64;
        assert!(previous_end <= MAX_IMAGE_BYTES);
    }
}

/// Coalesced replay must equal raw replay for this arbitrary base image.
fn check(base: &[u8], changes: &[Change]) {
    let expected = replay(base, changes);
    let coalesced = coalesce(changes).unwrap();
    assert_shape(&coalesced);
    assert_eq!(
        replay(base, &coalesced),
        expected,
        "base len {} changes {changes:#?}",
        base.len()
    );
}

#[test]
fn an_empty_decision_coalesces_to_nothing() {
    assert!(coalesce(&[]).unwrap().is_empty());
}

#[test]
fn overwritten_writes_collapse_to_their_final_bytes() {
    let changes = vec![
        write(10, vec![1; 40]),
        write(20, vec![2; 10]),
        write(0, vec![3; 5]),
    ];
    let coalesced = coalesce(&changes).unwrap();
    assert_eq!(
        coalesced,
        vec![
            write(0, vec![3; 5]),
            write(10, [vec![1; 10], vec![2; 10], vec![1; 20]].concat()),
        ]
    );
    let input: usize = changes.iter().map(write_len).sum();
    let output: usize = coalesced.iter().map(write_len).sum();
    assert_eq!(output, 45);
    assert!(output < input);
    for len in [0, 5, 10, 15, 30, 60, PAGE] {
        check(&pattern(len, 3), &changes);
    }
}

#[test]
fn adjacent_writes_merge_across_a_page_boundary() {
    let changes = vec![write(0, vec![7; PAGE]), write(PAGE, vec![8; PAGE])];
    assert_eq!(
        coalesce(&changes).unwrap(),
        vec![write(0, [vec![7; PAGE], vec![8; PAGE]].concat())]
    );
    for len in [0, PAGE, 2 * PAGE, 2 * PAGE + 5] {
        check(&pattern(len, 4), &changes);
    }
}

#[test]
fn truncate_then_extend_does_not_resurrect_old_bytes() {
    let changes = vec![
        write(2 * PAGE, vec![9; 100]),
        resize(PAGE + 1),
        resize(3 * PAGE),
        write(0, vec![1; 4]),
    ];
    assert_eq!(
        coalesce(&changes).unwrap(),
        vec![resize(PAGE + 1), write(0, vec![1; 4]), resize(3 * PAGE)]
    );
    for len in [0, 1, PAGE - 1, PAGE, PAGE + 1, 2 * PAGE, 3 * PAGE, 4 * PAGE] {
        let base = pattern(len, 5);
        let got = replay(&base, &changes);
        assert_eq!(got.len(), 3 * PAGE);
        assert_eq!(&got[..4], &[1; 4]);
        let kept = len.min(PAGE + 1);
        assert_eq!(&got[kept.min(4)..kept], &base[kept.min(4)..kept]);
        assert!(got[PAGE + 1..].iter().all(|&byte| byte == 0));
        check(&base, &changes);
    }
}

#[test]
fn a_write_crossing_a_truncation_keeps_only_its_prefix() {
    let changes = vec![write(PAGE - 10, vec![0xAA; 30]), resize(PAGE + 1)];
    assert_eq!(
        coalesce(&changes).unwrap(),
        vec![resize(PAGE + 1), write(PAGE - 10, vec![0xAA; 11])]
    );
    for len in [0, PAGE - 10, PAGE, 2 * PAGE] {
        check(&pattern(len, 6), &changes);
    }
}

#[test]
fn writes_without_a_resize_keep_their_extent_without_a_resize_record() {
    let changes = vec![write(10, vec![1; 5]), write(5000, vec![2; 10])];
    let coalesced = coalesce(&changes).unwrap();
    assert!(
        coalesced
            .iter()
            .all(|change| matches!(change, Change::Write { .. }))
    );
    assert_eq!(coalesced.len(), 2);
    for len in [0, 10, 100, 5000, 9000] {
        let base = pattern(len, 7);
        assert_eq!(replay(&base, &changes).len(), len.max(5010));
        check(&base, &changes);
    }
}

#[test]
fn an_explicit_shrink_discards_the_unwritten_base_suffix() {
    let changes = vec![resize(5000), write(4000, vec![3; 100])];
    assert_eq!(
        coalesce(&changes).unwrap(),
        vec![resize(5000), write(4000, vec![3; 100])]
    );
    for len in [0, 4000, 5000, 10000] {
        let base = pattern(len, 8);
        let got = replay(&base, &changes);
        assert_eq!(got.len(), 5000);
        let kept = len.min(4000);
        assert_eq!(&got[..kept], &base[..kept]);
        assert!(got[kept..4000].iter().all(|&byte| byte == 0));
        assert_eq!(&got[4000..4100], &[3; 100][..]);
        let tail: Vec<u8> = (4100..5000)
            .map(|index| if index < len { base[index] } else { 0 })
            .collect();
        assert_eq!(&got[4100..], &tail[..]);
        check(&base, &changes);
    }
}

#[test]
fn resize_only_decisions_materialize_the_smallest_length_then_the_final_one() {
    let changes = vec![resize(5000), resize(2000), resize(8000)];
    assert_eq!(
        coalesce(&changes).unwrap(),
        vec![resize(2000), resize(8000)]
    );
    for len in [0, 1000, 2500, 6000, 8000, 12000] {
        check(&pattern(len, 9), &changes);
    }
}

#[test]
fn a_later_write_over_a_reextended_gap_wins_over_the_truncated_write() {
    let changes = vec![
        write(200, vec![1; 100]),
        resize(250),
        write(220, vec![2; 60]),
        resize(260),
    ];
    assert_eq!(
        coalesce(&changes).unwrap(),
        vec![resize(250), write(200, [vec![1; 20], vec![2; 40]].concat())]
    );
    for len in [0, 100, 220, 300] {
        check(&pattern(len, 10), &changes);
    }
}

#[test]
fn a_densely_overwritten_decision_shrinks_to_its_final_extent() {
    let changes: Vec<Change> = (0..64)
        .map(|index| write(index * 8, vec![index as u8; 128]))
        .collect();
    let coalesced = coalesce(&changes).unwrap();
    let input: usize = changes.iter().map(write_len).sum();
    let output: usize = coalesced.iter().map(write_len).sum();
    assert_eq!(input, 64 * 128);
    assert_eq!(output, 63 * 8 + 128);
    assert!(output < input);
    assert_eq!(coalesced.len(), 1);
    for len in [0, 63 * 8, 600] {
        check(&pattern(len, 11), &changes);
    }
}

#[test]
fn huge_inputs_are_rejected_before_any_allocation() {
    let over = MAX_IMAGE_BYTES + 1;
    assert!(matches!(
        coalesce(&[Change::Resize(over)]),
        Err(Error::Invalid(_))
    ));
    for (offset, bytes) in [
        (MAX_IMAGE_BYTES, vec![1]),
        (u64::MAX, vec![1, 2]),
        (MAX_IMAGE_BYTES - 1, vec![1, 2]),
    ] {
        assert!(matches!(
            coalesce(&[Change::Write { offset, bytes }]),
            Err(Error::Invalid(_))
        ));
    }
    assert_eq!(
        coalesce(&[Change::Resize(MAX_IMAGE_BYTES)]).unwrap(),
        vec![Change::Resize(MAX_IMAGE_BYTES)]
    );
    let last = Change::Write {
        offset: MAX_IMAGE_BYTES - 1,
        bytes: vec![1],
    };
    assert_eq!(coalesce(std::slice::from_ref(&last)).unwrap(), vec![last]);
    // Empty writes are no-ops even at an impossible offset, as in the view.
    assert!(
        coalesce(&[Change::Write {
            offset: u64::MAX,
            bytes: Vec::new(),
        }])
        .unwrap()
        .is_empty()
    );
}

#[test]
fn exhaustive_short_sequences_match_an_independent_vec_model() {
    let options = [
        resize(0),
        resize(1),
        resize(PAGE - 1),
        resize(PAGE),
        resize(PAGE + 2),
        resize(2 * PAGE),
        write(0, vec![9, 8]),
        write(PAGE - 1, vec![7, 6, 5]),
        write(PAGE + 1, vec![4, 3, 2, 1]),
        write(1, vec![0xAB; 3]),
        write(PAGE + 10, vec![1; 6]),
    ];
    let bases = [0, 1, 3, PAGE - 1, PAGE, PAGE + 1, 2 * PAGE + 10];
    for first in 0..options.len() {
        for second in 0..options.len() {
            for third in 0..options.len() {
                let sequence = [&options[first], &options[second], &options[third]];
                for len in bases {
                    let base = pattern(len, 12);
                    for taken in 1..=3 {
                        let changes: Vec<Change> = sequence[..taken]
                            .iter()
                            .map(|change| (**change).clone())
                            .collect();
                        check(&base, &changes);
                    }
                }
            }
        }
    }
}

fn next(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

#[test]
fn deterministic_random_sequences_match_an_independent_vec_model() {
    let bases = [0, 1, 17, PAGE - 2, PAGE, PAGE + 3, 3 * PAGE + 51];
    let mut state = 0x9E37_79B9_7F4A_7C15;
    for _ in 0..1500 {
        let count = 1 + (next(&mut state) % 20) as usize;
        let mut changes = Vec::with_capacity(count);
        for _ in 0..count {
            let value = next(&mut state);
            if value.is_multiple_of(4) {
                changes.push(Change::Resize(value % (4 * PAGE as u64 + 64)));
            } else {
                let offset = value % (4 * PAGE as u64);
                let len = 1 + (next(&mut state) % (PAGE as u64 + 24)) as usize;
                let bytes: Vec<u8> = (0..len).map(|_| next(&mut state) as u8).collect();
                changes.push(Change::Write { offset, bytes });
            }
        }
        for len in bases {
            check(&pattern(len, 13), &changes);
        }
    }
}
