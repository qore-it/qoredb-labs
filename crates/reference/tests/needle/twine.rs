//! Twine predicate over the exact 13-byte suffix modulo 337.
use super::format::{MODULUS, Result, Suffix, need};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Chosen {
    pub a: u16,
    pub value: u16,
    pub failed: u16,
    pub evals: u64,
}

pub fn eval(suffix: &Suffix, a: u16) -> u16 {
    let mut value = 0u32;
    for &byte in suffix {
        value = (value * u32::from(a) + u32::from(byte)) % u32::from(MODULUS);
    }
    value as u16
}

pub fn choose(new: &Suffix, occupants: &[&Suffix]) -> Result<Chosen> {
    need(!occupants.contains(&new), "predicate-present")?;
    let mut evals = 0u64;
    for (failed, a) in (0..MODULUS).enumerate() {
        let value = eval(new, a);
        evals += 1;
        let mut clash = false;
        for old in occupants {
            evals += 1;
            if eval(old, a) == value {
                clash = true;
                break;
            }
        }
        if !clash {
            return Ok(Chosen {
                a,
                value,
                failed: failed as u16,
                evals,
            });
        }
    }
    Err("no-coordinate")
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Geometry {
    pub high_bits: u16,
    pub suffix_bytes: usize,
    pub ordinal_bytes: usize,
    pub slots: usize,
    pub slot_bytes: usize,
    pub header_bytes: usize,
    pub page_bytes: usize,
    pub degree: usize,
    pub max_occupant_roots: usize,
    pub modulus: u16,
    pub slot_block_bytes: usize,
    pub fits_page: bool,
    pub finite_choice: bool,
}

pub fn geometry(high_bits: u16, ordinal_bytes: u16) -> Geometry {
    let suffix_bytes = (128 - usize::from(high_bits)) / 8;
    let ordinal_bytes = usize::from(ordinal_bytes);
    let slot_bytes = suffix_bytes + ordinal_bytes;
    let slots = (512 - 8) / slot_bytes;
    let header_bytes = 8;
    let slot_block_bytes = slots * slot_bytes;
    Geometry {
        high_bits,
        suffix_bytes,
        ordinal_bytes,
        slots,
        slot_bytes,
        header_bytes,
        page_bytes: 512,
        degree: suffix_bytes - 1,
        max_occupant_roots: slots * (suffix_bytes - 1),
        modulus: MODULUS,
        slot_block_bytes,
        fits_page: slot_block_bytes <= 504 && 512 - header_bytes >= slot_block_bytes,
        finite_choice: slots * (suffix_bytes - 1) < usize::from(MODULUS),
    }
}

pub fn geometry_checks() -> Vec<Geometry> {
    let mut out = Vec::new();
    for high in [16u16, 24, 32, 40] {
        for ord in [6u16, 8] {
            let g = geometry(high, ord);
            assert!(g.fits_page && g.finite_choice, "geometry {g:?}");
            assert!(256 < usize::from(MODULUS), "alphabet");
            out.push(g);
        }
    }
    let needle = geometry(24, 8);
    assert_eq!(
        (
            needle.suffix_bytes,
            needle.slots,
            needle.slot_bytes,
            needle.slot_block_bytes
        ),
        (13, 24, 21, 504)
    );
    out
}

pub fn hard_checks() -> bool {
    let mut left = [0u8; 13];
    let mut right = [0u8; 13];
    left[0] = 1;
    right[12] = 1;
    let chosen = choose(&right, &[&left]).unwrap();
    let rule = super::format::Rule::from_coordinate(1, 2, chosen.a, chosen.value).unwrap();
    assert!(!rule.matches(&left));
    assert!(rule.matches(&right));
    let mut far = [255u8; 13];
    let mut far2 = [255u8; 13];
    far[4] = 7;
    far2[9] = 7;
    let c2 = choose(&far2, &[&far]).unwrap();
    assert!(c2.a < MODULUS && c2.value < MODULUS);
    let full: Vec<Suffix> = (0..24u8)
        .map(|i| {
            let mut s = [0x5au8; 13];
            s[12] = i;
            s
        })
        .collect();
    let refs: Vec<&Suffix> = full.iter().collect();
    let mut new = [0x77u8; 13];
    new[0] = 9;
    let c3 = choose(&new, &refs).unwrap();
    for old in &full {
        let coeff = u32::from(c3.a) * u32::from(MODULUS) + u32::from(c3.value);
        assert_ne!(eval(old, c3.a), c3.value, "coeff {coeff}");
    }
    assert_eq!(eval(&new, c3.a), c3.value);
    true
}
