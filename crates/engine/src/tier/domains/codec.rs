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
pub(super) fn encode(k: usize, role: usize, raw: &[u8]) -> Vec<u8> {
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

/// Recovers `span` of a `length`-byte range from exactly `k` stored roles.
///
/// Each piece is sliced for symbols `span.start / k .. span.end.div_ceil(k)`,
/// in any order with distinct role ids. Returns the requested bytes only when
/// the canonical zero padding past `length` is intact at `span.end == length`
/// and the SHA-256 of the selected bytes is `digest`. Malformed widths, roles,
/// offsets, lengths or contents return `None`. An empty span is malformed.
pub(super) fn decode(
    k: usize,
    pieces: &[(usize, &[u8])],
    span: Range<usize>,
    length: usize,
    digest: &[u8],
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
    (Sha256::digest(&window).as_slice() == digest).then_some(window)
}
