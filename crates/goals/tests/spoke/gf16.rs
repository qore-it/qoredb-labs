//! GF(16) arithmetic and the 240-element affine rotation group.

pub const SITES: usize = 16;
pub const ROTATIONS: usize = 240;

pub fn mul(mut a: u8, mut b: u8) -> u8 {
    let mut product = 0u8;
    for _ in 0..4 {
        if b & 1 != 0 {
            product ^= a;
        }
        let high = a & 8 != 0;
        a <<= 1;
        if high {
            a ^= 0x13;
        }
        b >>= 1;
    }
    product & 0x0f
}

pub fn affine_rotations() -> Vec<[u8; SITES]> {
    let mut rotations = Vec::with_capacity(ROTATIONS);
    for a in 1u8..16 {
        for b in 0u8..16 {
            rotations.push(std::array::from_fn(|x| mul(a, x as u8) ^ b));
        }
    }
    rotations
}

pub fn inverse(perm: &[u8; SITES]) -> [u8; SITES] {
    let mut inv = [0u8; SITES];
    for (from, &to) in perm.iter().enumerate() {
        inv[to as usize] = from as u8;
    }
    inv
}

pub struct RotationStats {
    pub rotations: usize,
    pub all_permutations: bool,
    pub distinct: bool,
    pub base_ordered_pairs_checked: usize,
    pub pair_images_all_distinct: bool,
}

pub fn validate_rotations(rotations: &[[u8; SITES]]) -> RotationStats {
    use std::collections::HashSet;
    let unique: HashSet<_> = rotations.iter().collect();
    let all_permutations = rotations.iter().all(|perm| {
        let set: HashSet<_> = perm.iter().copied().collect();
        set.len() == SITES && perm.iter().all(|&s| (s as usize) < SITES)
    });
    let mut base_ordered_pairs_checked = 0usize;
    let mut pair_images_all_distinct = true;
    for x0 in 0..SITES {
        for x1 in 0..SITES {
            if x0 == x1 {
                continue;
            }
            base_ordered_pairs_checked += 1;
            let images: HashSet<_> = rotations.iter().map(|perm| (perm[x0], perm[x1])).collect();
            if images.len() != ROTATIONS || images.iter().any(|&(a, b)| a == b) {
                pair_images_all_distinct = false;
            }
        }
    }
    RotationStats {
        rotations: rotations.len(),
        all_permutations,
        distinct: unique.len() == rotations.len(),
        base_ordered_pairs_checked,
        pair_images_all_distinct,
    }
}
