//! Four rows of a systematic (4,2) code over GF(256), modulus 0x11d.
use super::*;

const fn twice(v: u8) -> u8 {
    (v << 1) ^ if v & 0x80 != 0 { 0x1d } else { 0 }
}

const DIV_THREE: [u8; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let b = i as u8;
        table[(b ^ twice(b)) as usize] = b;
        i += 1;
    }
    table
};

fn symbol(role: usize, a: u8, b: u8) -> u8 {
    match role {
        0 => a,
        1 => b,
        2 => a ^ b,
        3 => a ^ twice(b),
        _ => unreachable!("four roles"),
    }
}

fn solve(i: usize, j: usize, x: u8, y: u8) -> [u8; 2] {
    match (i, j) {
        (0, 1) => [x, y],
        (0, 2) => [x, x ^ y],
        (0, 3) => {
            let v = x ^ y;
            [x, (v >> 1) ^ if v & 1 == 0 { 0 } else { 0x8e }]
        }
        (1, 2) => [x ^ y, x],
        (1, 3) => [twice(x) ^ y, x],
        (2, 3) => {
            let b = DIV_THREE[(x ^ y) as usize];
            [x ^ b, b]
        }
        _ => unreachable!("distinct ordered roles"),
    }
}

pub(super) fn encode(role: usize, raw: &[u8]) -> Vec<u8> {
    raw.chunks(2)
        .map(|p| symbol(role, p[0], p.get(1).copied().unwrap_or(0)))
        .collect()
}

pub(super) fn decode(
    first: (usize, &[u8]),
    second: (usize, &[u8]),
    span: &Range<usize>,
    length: usize,
    expected: &[u8],
) -> Option<Vec<u8>> {
    let ((i, x), (j, y)) = if first.0 < second.0 {
        (first, second)
    } else {
        (second, first)
    };
    let n = span.end.div_ceil(2) - span.start / 2;
    if i == j || j > 3 || x.len() != n || y.len() != n {
        return None;
    }
    let mut raw = Vec::with_capacity(n * 2);
    for (&a, &b) in x.iter().zip(y) {
        raw.extend_from_slice(&solve(i, j, a, b));
    }
    if span.end == length && length % 2 == 1 && raw.last() != Some(&0) {
        return None;
    }
    if span.start % 2 == 1 {
        raw.remove(0);
    }
    raw.truncate(span.len());
    (Sha256::digest(&raw).as_slice() == expected).then_some(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pair_is_a_basis_for_every_byte_pair() {
        for v in 0..=u16::MAX {
            let [a, b] = v.to_be_bytes();
            for i in 0..3 {
                for j in i + 1..4 {
                    assert_eq!(solve(i, j, symbol(i, a, b), symbol(j, a, b)), [a, b]);
                }
            }
        }
    }

    #[test]
    fn uneven_spans_round_outward_but_authenticate_only_the_selected_frame() {
        let source = [0x8c, 0xf9, 0, 1, 3, 43, 5, 78, 123, 34, 166];
        for len in 1..=source.len() {
            for start in 0..len {
                for end in start + 1..=len {
                    let span = start..end;
                    let expected = Sha256::digest(&source[span.clone()]);
                    let offsets = start / 2..end.div_ceil(2);
                    for i in 0..4 {
                        for j in 0..4 {
                            let a = encode(i, &source[..len]);
                            let b = encode(j, &source[..len]);
                            let restored = decode(
                                (i, &a[offsets.clone()]),
                                (j, &b[offsets.clone()]),
                                &span,
                                len,
                                &expected,
                            );
                            assert_eq!(
                                restored.as_deref(),
                                (i != j).then_some(&source[span.clone()])
                            );
                        }
                    }
                }
            }
        }
        let hash = Sha256::digest([42]);
        assert!(decode((0, &[42]), (1, &[1]), &(0..1), 1, &hash).is_none());
        assert!(decode((0, &[42]), (1, &[1]), &(0..1), 2, &hash).is_some());
    }
}
