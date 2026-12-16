//! The row code and the online slot choice, independent of any media.

use super::super::{code, pick};
use super::support::content;

#[test]
fn field_arithmetic_matches_the_existing_two_row_code() {
    assert_eq!(code::xtime(0x80), 0x1d);
    assert_eq!(code::xtime(0x01), 0x02);
    assert_eq!(code::multiply(1, 0xa5), 0xa5);
    assert_eq!(code::multiply(0xa5, 1), 0xa5);
    assert_eq!(code::weight(0), 1);
    assert_eq!(code::weight(3), 8);
    assert_eq!(code::inverse(0), None);
    for byte in 1..=255u8 {
        let inverse = code::inverse(byte).unwrap();
        assert_eq!(code::multiply(byte, inverse), 1, "byte {byte}");
    }
}

#[test]
fn every_basis_recovers_and_any_damage_is_rejected() {
    for k in 2..=4 {
        assert!(code::complete(k));
        let n = k + 2;
        for length in [1usize, 2, 3, 5, 7, 8, 17] {
            let raw = content(length as u64, length);
            let rows = code::encode(&raw, k);
            assert_eq!(rows.len(), n);
            assert!(
                rows.iter()
                    .all(|row| row.len() as u64 == code::piece(length as u64, k))
            );
            for mask in 0..1u32 << n {
                if mask.count_ones() as usize != k {
                    continue;
                }
                let basis = (0..n)
                    .filter(|role| (mask >> role) & 1 == 1)
                    .collect::<Vec<_>>();
                let pieces = basis
                    .iter()
                    .map(|&role| rows[role].as_slice())
                    .collect::<Vec<_>>();
                assert_eq!(
                    code::recover(&basis, &pieces, k, length as u64).as_deref(),
                    Some(raw.as_slice()),
                    "k={k} length={length} basis={basis:?}"
                );
            }
            let basis = (0..k).collect::<Vec<_>>();
            for damaged in 0..n {
                let mut bad = rows.clone();
                bad[damaged][0] ^= 1;
                let pieces = basis
                    .iter()
                    .map(|&role| bad[role].as_slice())
                    .collect::<Vec<_>>();
                let recovered = code::recover(&basis, &pieces, k, length as u64);
                if damaged < k {
                    assert!(
                        recovered.as_deref() != Some(raw.as_slice()),
                        "k={k} damage={damaged}"
                    );
                } else {
                    assert_eq!(recovered.as_deref(), Some(raw.as_slice()));
                    assert_ne!(code::encode(&raw, k)[damaged], bad[damaged]);
                }
            }
            assert!(code::recover(&[0, 0], &[&rows[0], &rows[1]], 2, length as u64).is_none());
            assert!(code::recover(&[0, 1], &[&rows[0][1..], &rows[1]], 2, length as u64).is_none());
            assert!(code::recover(&[0, 9], &[&rows[0], &rows[1]], 2, length as u64).is_none());
        }
        let length = if 9 % k == 0 { 10 } else { 9 };
        let raw = content(9, length);
        let mut padded = code::encode(&raw, k);
        let last = padded[1].len() - 1;
        padded[1][last] ^= 1;
        let basis = (0..k).collect::<Vec<_>>();
        let pieces = basis
            .iter()
            .map(|&role| padded[role].as_slice())
            .collect::<Vec<_>>();
        assert!(
            code::recover(&basis, &pieces, k, length as u64).is_none(),
            "k={k} noncanonical pad"
        );
    }
}

#[test]
fn extra_groups_take_the_least_loaded_of_the_two_slots() {
    let mut links = vec![vec![0u64; 8]; 8];
    links[0][2] = 100;
    links[0][3] = 10;
    assert_eq!(pick(&links, &[0], 1), 3);
    links[0][2] = 7;
    assert_eq!(pick(&links, &[0], 1), 2);
    links[0][4] = 9;
    links[5][4] = 1;
    links[3][5] = 9;
    links[5][5] = 1;
    assert_eq!(pick(&links, &[0, 5], 2), 5);
    links[0][4] = 1;
    links[3][5] = 1;
    links[0][5] = 0;
    links[5][4] = 0;
    assert_eq!(pick(&links, &[0, 5], 2), 4);
    links[0][6] = 9;
    links[5][6] = 0;
    links[0][7] = 8;
    links[5][7] = 8;
    assert_eq!(pick(&links, &[0, 5], 3), 7);
}
