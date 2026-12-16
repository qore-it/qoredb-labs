//! Generator rows of the systematic (k+2,k) code and their inverse.
use super::gf;

pub(super) const K_MAX: usize = 4;
pub(super) const ROLES: usize = K_MAX + 2;

/// Coefficients of one stored role over the `k` systematic roles.
pub(super) fn row(k: usize, role: usize) -> [u8; K_MAX] {
    let mut coeffs = [0u8; K_MAX];
    if role < k {
        coeffs[role] = 1;
    } else if role == k {
        coeffs[..k].fill(1);
    } else {
        for (j, c) in coeffs[..k].iter_mut().enumerate() {
            *c = 1 << j;
        }
    }
    coeffs
}

/// Inverse of the leading `k x k` block of `m`, or `None` when singular.
pub(super) fn invert(m: &[[u8; K_MAX]; K_MAX], k: usize) -> Option<[[u8; K_MAX]; K_MAX]> {
    let mut left = *m;
    let mut right = [[0u8; K_MAX]; K_MAX];
    for (i, r) in right.iter_mut().enumerate().take(k) {
        r[i] = 1;
    }
    for col in 0..k {
        let pivot = (col..k).find(|&r| left[r][col] != 0)?;
        left.swap(col, pivot);
        right.swap(col, pivot);
        let scale = gf::inv(left[col][col]);
        if scale != 1 {
            for v in left[col].iter_mut().take(k) {
                *v = gf::mul(*v, scale);
            }
            for v in right[col].iter_mut().take(k) {
                *v = gf::mul(*v, scale);
            }
        }
        for r in 0..k {
            let factor = left[r][col];
            if r == col || factor == 0 {
                continue;
            }
            for c in 0..k {
                let (down, over) = (left[col][c], right[col][c]);
                left[r][c] ^= gf::mul(factor, down);
                right[r][c] ^= gf::mul(factor, over);
            }
        }
    }
    Some(right)
}
