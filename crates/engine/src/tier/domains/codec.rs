//! Systematic byte stripes with XOR and weighted parity over GF(256), modulus 0x11d.
use matrix::{K_MAX, ROLES};
use sha2::{Digest, Sha256};
use std::ops::Range;

mod gf;
mod matrix;
#[cfg(test)]
mod tests;

/// One stored piece of a range.
///
/// Callers pass `2 <= k <= 4` and `role < k + 2`; any other pair is a
/// contract violation, so this panics instead of returning a wrong piece.
/// The piece holds `ceil(raw.len() / k)` bytes.
pub(crate) fn encode(k: usize, role: usize, raw: &[u8]) -> Vec<u8> {
    assert!(matches!(k, 2..=4), "code width is 2..=4");
    assert!(role < k + 2, "code role is below k+2");
    let mut out = vec![0u8; raw.len().div_ceil(k)];
    if role < k {
        for (t, o) in out.iter_mut().enumerate() {
            *o = raw.get(t * k + role).copied().unwrap_or(0);
        }
        return out;
    }
    for (t, o) in out.iter_mut().enumerate() {
        let base = t * k;
        let mut v = 0;
        for j in 0..k {
            let a = raw.get(base + j).copied().unwrap_or(0);
            v ^= if role == k {
                a
            } else {
                gf::POW2[j][a as usize]
            };
        }
        *o = v;
    }
    out
}

/// Project matching symbol positions. The caller must authenticate the completed file.
pub(super) fn project(target: usize, a: (usize, &[u8]), b: (usize, &[u8])) -> Option<Vec<u8>> {
    if target >= 4
        || a.0 >= 4
        || b.0 >= 4
        || target == a.0
        || target == b.0
        || a.1.len() != b.1.len()
    {
        return None;
    }
    let mut rows = [[0; K_MAX]; K_MAX];
    rows[0] = matrix::row(2, a.0);
    rows[1] = matrix::row(2, b.0);
    let inverse = matrix::invert(&rows, 2)?;
    let wanted = matrix::row(2, target);
    let scale = |i: usize| gf::mul(wanted[0], inverse[0][i]) ^ gf::mul(wanted[1], inverse[1][i]);
    let (x, y) = (scale(0), scale(1));
    let table = gf::all();
    Some(
        a.1.iter()
            .zip(b.1)
            .map(|(&i, &j)| table[x as usize][i as usize] ^ table[y as usize][j as usize])
            .collect(),
    )
}

#[test]
fn any_two_other_roles_reproduce_noncontiguous_symbols_including_padding() {
    let bytes = (0..=254).collect::<Vec<u8>>();
    let encoded: Vec<_> = (0..4).map(|role| encode(2, role, &bytes)).collect();
    for i in 0..4 {
        for j in 0..4 {
            for t in 0..4 {
                for first in 0..8 {
                    let slice = |x: usize| {
                        encoded[x]
                            .iter()
                            .skip(first)
                            .step_by(8)
                            .copied()
                            .collect::<Vec<_>>()
                    };
                    let v = project(t, (i, &slice(i)), (j, &slice(j)));
                    assert_eq!(v, (i != j && i != t && j != t).then(|| slice(t)));
                }
            }
        }
    }
}

/// Recovers `span` of a `length`-byte range from exactly `k` stored roles.
///
/// Each piece is sliced for symbols `span.start / k .. span.end.div_ceil(k)`,
/// in any order with distinct role ids. Returns the requested bytes only when
/// the canonical zero padding past `length` is intact at `span.end == length`
/// and the SHA-256 of the selected bytes is `digest`. Malformed widths, roles,
/// offsets, lengths or contents return `None`. An empty span is malformed.
pub(crate) fn decode(
    k: usize,
    pieces: &[(usize, &[u8])],
    span: Range<usize>,
    length: usize,
    digest: &[u8],
) -> Option<Vec<u8>> {
    let window = recover(k, pieces, span, length)?;
    (Sha256::digest(&window).as_slice() == digest).then_some(window)
}

#[cfg(feature = "quorum")]
pub(crate) fn data_page(
    k: usize,
    role: usize,
    pieces: &[(usize, &[u8])],
    digest: &[u8; 32],
) -> Option<Vec<u8>> {
    if role >= k || !(2..=4).contains(&k) {
        return None;
    }
    let page = systematic(k, role, pieces, 4096)?;
    (Sha256::digest(&page).as_slice() == digest).then_some(page)
}

/// The caller must authenticate this output before use.
#[cfg(feature = "quorum")]
pub(crate) fn systematic(
    k: usize,
    role: usize,
    pieces: &[(usize, &[u8])],
    width: usize,
) -> Option<Vec<u8>> {
    if role >= k || !(2..=4).contains(&k) || !matches!(width, 512 | 4096) {
        return None;
    }
    let len = k * width;
    let raw = recover(k, pieces, 0..len, len)?;
    Some(raw.into_iter().skip(role).step_by(k).collect())
}

fn recover(
    k: usize,
    pieces: &[(usize, &[u8])],
    span: Range<usize>,
    length: usize,
) -> Option<Vec<u8>> {
    if !matches!(k, 2..=4) || pieces.len() != k || span.start >= span.end || span.end > length {
        return None;
    }
    let first = span.start / k;
    let n = span.end.div_ceil(k) - first;
    let mut slot: [Option<&[u8]>; ROLES] = [None; ROLES];
    let mut seen = 0u8;
    for &(role, bytes) in pieces {
        if role >= k + 2 || bytes.len() != n || seen & (1 << role) != 0 {
            return None;
        }
        seen |= 1 << role;
        slot[role] = Some(bytes);
    }
    let mut window = vec![0u8; n.checked_mul(k)?];
    let systematic = (1u8 << k) - 1;
    if seen & systematic == systematic {
        // Healthy systematic set: the stripes are the answer, no inversion.
        let mut direct: [&[u8]; K_MAX] = [&[]; K_MAX];
        for (j, piece) in direct.iter_mut().enumerate().take(k) {
            *piece = slot[j]?;
        }
        for (t, cell) in window.chunks_exact_mut(k).enumerate() {
            for (dst, piece) in cell.iter_mut().zip(direct) {
                *dst = piece[t];
            }
        }
    } else {
        let mut known = [[0u8; K_MAX]; K_MAX];
        for (i, &(role, _)) in pieces.iter().enumerate() {
            known[i] = matrix::row(k, role);
        }
        let inverse = matrix::invert(&known, k)?;
        let product = gf::all();
        let mut symbols = [0u8; K_MAX];
        for (t, cell) in window.chunks_exact_mut(k).enumerate() {
            for (symbol, &(_, bytes)) in symbols.iter_mut().zip(pieces) {
                *symbol = bytes[t];
            }
            for (j, dst) in cell.iter_mut().enumerate() {
                let mut v = 0;
                for (i, &b) in symbols.iter().enumerate().take(k) {
                    v ^= product[inverse[j][i] as usize][b as usize];
                }
                *dst = v;
            }
        }
    }
    let base = first * k;
    if span.end == length && window[length - base..].iter().any(|&v| v != 0) {
        return None;
    }
    if span.start > base {
        window.drain(..span.start - base);
    }
    window.truncate(span.len());
    Some(window)
}

#[cfg(all(feature = "quorum", feature = "domain-trial"))]
pub(crate) fn repair_page(k: usize, role: usize, pieces: &[(usize, &[u8])]) -> Option<Vec<u8>> {
    if !(2..=4).contains(&k) || role >= k + 2 || pieces.iter().any(|(donor, _)| *donor == role) {
        return None;
    }
    let len = k * 4096;
    let raw = recover(k, pieces, 0..len, len)?;
    Some(encode(k, role, &raw))
}
