use super::*;

fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn payload(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(73) ^ seed)
        .collect()
}

fn media(k: usize, raw: &[u8]) -> Vec<Vec<u8>> {
    (0..k + 2).map(|r| encode(k, r, raw)).collect()
}

/// Unordered selections of `k` roles from `0..k+2`.
fn subsets(k: usize) -> Vec<Vec<usize>> {
    fn walk(k: usize, next: usize, roles: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if roles.len() == k {
            out.push(roles.clone());
            return;
        }
        for r in next..k + 2 {
            roles.push(r);
            walk(k, r + 1, roles, out);
            roles.pop();
        }
    }
    let mut out = Vec::new();
    walk(k, 0, &mut Vec::new(), &mut out);
    out
}

/// Every ordering of every `k`-role subset.
fn bases(k: usize) -> Vec<Vec<usize>> {
    fn walk(k: usize, roles: &mut Vec<usize>, used: &mut [bool], out: &mut Vec<Vec<usize>>) {
        if roles.len() == k {
            out.push(roles.clone());
            return;
        }
        for r in 0..k + 2 {
            if !used[r] {
                used[r] = true;
                roles.push(r);
                walk(k, roles, used, out);
                roles.pop();
                used[r] = false;
            }
        }
    }
    let mut out = Vec::new();
    walk(k, &mut Vec::new(), &mut vec![false; k + 2], &mut out);
    out
}

fn sliced<'a>(
    media: &'a [Vec<u8>],
    roles: &[usize],
    first: usize,
    n: usize,
) -> Vec<(usize, &'a [u8])> {
    roles
        .iter()
        .map(|&r| (r, &media[r][first..first + n]))
        .collect()
}

fn spans(len: usize, extra: usize) -> Vec<Range<usize>> {
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut out = vec![0..len, 0..1, len - 1..len, len / 2..len / 2 + 1];
    for _ in 0..extra {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let start = (state >> 33) as usize % len;
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let end = start + 1 + (state >> 33) as usize % (len - start);
        out.push(start..end);
    }
    out
}

#[test]
fn encode_holds_ceil_symbols_for_every_role() {
    for k in 2..=4 {
        for len in 0..=25 {
            let raw = payload(len, 3);
            for role in 0..k + 2 {
                assert_eq!(encode(k, role, &raw).len(), len.div_ceil(k));
            }
        }
    }
}

#[test]
fn systematic_roles_are_every_kth_byte_zero_padded() {
    for k in 2..=4 {
        for len in 0..=25 {
            let raw = payload(len, 0x77);
            for j in 0..k {
                let piece = encode(k, j, &raw);
                for (t, &b) in piece.iter().enumerate() {
                    assert_eq!(b, raw.get(t * k + j).copied().unwrap_or(0), "k={k} j={j}");
                }
            }
        }
    }
}

#[test]
fn parity_rows_are_the_xor_and_the_two_power_combination() {
    for k in 2..=4 {
        for len in 0..=25 {
            let raw = payload(len, 0x19);
            let stripes: Vec<Vec<u8>> = (0..k).map(|j| encode(k, j, &raw)).collect();
            let xor = encode(k, k, &raw);
            let combination = encode(k, k + 1, &raw);
            for t in 0..stripes[0].len() {
                let expected = stripes.iter().fold(0u8, |acc, s| acc ^ s[t]);
                assert_eq!(xor[t], expected);
                let expected = stripes
                    .iter()
                    .enumerate()
                    .fold(0u8, |acc, (j, s)| acc ^ gf::POW2[j][s[t] as usize]);
                assert_eq!(combination[t], expected);
            }
        }
    }
}

/// Byte-for-byte the (4,2) media of `tier/pool/code/math.rs`: even bytes,
/// zero-padded odd bytes, their xor and the xtime combination.
#[test]
fn k2_media_match_the_fixed_corpus() {
    let raw = [
        0x8c, 0xf9, 0x00, 0x01, 0x03, 0x2b, 0x05, 0x4e, 0x7b, 0x22, 0xa6,
    ];
    let pieces = media(2, &raw);
    assert_eq!(pieces[0], [140, 0, 3, 5, 123, 166]);
    assert_eq!(pieces[1], [249, 1, 43, 78, 34, 0]);
    assert_eq!(pieces[2], [117, 1, 40, 75, 89, 166]);
    assert_eq!(pieces[3], [99, 2, 85, 153, 63, 166]);
}

#[test]
fn k3_media_match_the_fixed_corpus() {
    let raw = [0x00, 0xff, 0x7f, 0x80, 0x01, 0x9a, 0x33, 0xc4];
    let pieces = media(3, &raw);
    assert_eq!(pieces[0], [0, 128, 51]);
    assert_eq!(pieces[1], [255, 1, 196]);
    assert_eq!(pieces[2], [127, 154, 0]);
    assert_eq!(pieces[3], [128, 27, 247]);
    assert_eq!(pieces[4], [2, 208, 166]);
}

#[test]
fn k4_media_match_the_fixed_corpus() {
    let raw = [
        0xde, 0xad, 0xbe, 0xef, 0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66,
    ];
    let pieces = media(4, &raw);
    assert_eq!(pieces[0], [222, 0, 68]);
    assert_eq!(pieces[1], [173, 17, 85]);
    assert_eq!(pieces[2], [190, 34, 102]);
    assert_eq!(pieces[3], [239, 51, 0]);
    assert_eq!(pieces[4], [34, 0, 119]);
    assert_eq!(pieces[5], [112, 47, 107]);
}

#[test]
fn every_role_subset_inverts_the_generator() {
    for k in 2..=4 {
        for roles in subsets(k) {
            let mut known = [[0u8; K_MAX]; K_MAX];
            for (i, &role) in roles.iter().enumerate() {
                known[i] = matrix::row(k, role);
            }
            let inverse = matrix::invert(&known, k).expect("every k rows are a basis");
            for (i, row) in known.iter().enumerate().take(k) {
                for (j, _) in inverse[0].iter().enumerate().take(k) {
                    let dot = (0..k).fold(0u8, |acc, c| acc ^ gf::mul(row[c], inverse[c][j]));
                    assert_eq!(dot, u8::from(i == j), "k={k} roles={roles:?}");
                }
            }
        }
    }
}

#[test]
fn a_singular_generator_has_no_inverse() {
    let mut duplicated = [[0u8; K_MAX]; K_MAX];
    duplicated[0] = matrix::row(2, 0);
    duplicated[1] = matrix::row(2, 0);
    assert!(matrix::invert(&duplicated, 2).is_none());
}

#[test]
fn every_ordered_basis_recovers_every_span() {
    for k in 2..=4 {
        for len in 1..=9 {
            let raw = payload(len, 0x5a);
            let pieces = media(k, &raw);
            for start in 0..len {
                for end in start + 1..=len {
                    let span = start..end;
                    let digest = sha(&raw[span.clone()]);
                    let first = start / k;
                    let n = end.div_ceil(k) - first;
                    for roles in bases(k) {
                        let view = sliced(&pieces, &roles, first, n);
                        assert_eq!(
                            decode(k, &view, span.clone(), len, &digest).as_deref(),
                            Some(&raw[span.clone()]),
                            "k={k} len={len} span={span:?} roles={roles:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn wider_lengths_and_unaligned_spans_survive_every_order() {
    for k in 2..=4 {
        for len in [10, 11, 16, 17, 32, 33, 63] {
            let raw = payload(len, 0x11);
            let pieces = media(k, &raw);
            let all = bases(k);
            for span in spans(len, 20) {
                let digest = sha(&raw[span.clone()]);
                let first = span.start / k;
                let n = span.end.div_ceil(k) - first;
                for roles in &all {
                    let view = sliced(&pieces, roles, first, n);
                    assert_eq!(
                        decode(k, &view, span.clone(), len, &digest).as_deref(),
                        Some(&raw[span.clone()]),
                        "k={k} len={len} span={span:?} roles={roles:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn every_two_byte_range_survives_every_pair() {
    for value in 0..=u16::MAX {
        let raw = value.to_be_bytes();
        let pieces = media(2, &raw);
        let digest = sha(&raw);
        for roles in subsets(2) {
            let view = sliced(&pieces, &roles, 0, 1);
            assert_eq!(
                decode(2, &view, 0..2, 2, &digest).as_deref(),
                Some(&raw[..]),
                "value={value} roles={roles:?}"
            );
        }
    }
}

#[test]
fn padding_is_canonical_and_checked_at_the_range_end() {
    for k in 2..=4 {
        for len in 1..=17 {
            let tail = len % k;
            if tail == 0 {
                continue;
            }
            let raw = payload(len, 0x2c);
            let pieces = media(k, &raw);
            let last = pieces[0].len() - 1;
            for j in 0..k {
                let expected = if j < tail { raw[len - tail + j] } else { 0 };
                assert_eq!(pieces[j][last], expected, "k={k} len={len} j={j}");
            }
            let digest = sha(&raw);
            let systematic: Vec<usize> = (0..k).collect();
            let view = sliced(&pieces, &systematic, 0, last + 1);
            assert!(decode(k, &view, 0..len, len, &digest).is_some());

            // A corrupted padding symbol is not covered by the span digest.
            let mut corrupt = pieces.clone();
            corrupt[k - 1][last] ^= 0x80;
            let view = sliced(&corrupt, &systematic, 0, last + 1);
            assert!(decode(k, &view, 0..len, len, &digest).is_none());

            // The same zero must be implied by a parity-only basis.
            corrupt[k - 1][last] ^= 0x80;
            corrupt[k][last] ^= 0x01;
            let with_parity: Vec<usize> = (0..k - 1).chain([k]).collect();
            let view = sliced(&corrupt, &with_parity, 0, last + 1);
            assert!(decode(k, &view, 0..len, len, &digest).is_none());
        }
    }
}

#[test]
fn a_shorter_span_does_not_certify_the_padding() {
    let k = 3;
    let raw = payload(8, 0x31);
    let mut pieces = media(k, &raw);
    let last = pieces[0].len() - 1;
    pieces[k - 1][last] ^= 0x80;
    let systematic: Vec<usize> = (0..k).collect();
    let span = 0..7;
    let view = sliced(&pieces, &systematic, 0, 3);
    let digest = sha(&raw[span.clone()]);
    assert_eq!(
        decode(k, &view, span, 8, &digest).as_deref(),
        Some(&raw[..7])
    );
}

#[test]
fn corrupt_payload_fails_the_digest() {
    for k in 2..=4 {
        let len = 7;
        let raw = payload(len, 0x6d);
        let pieces = media(k, &raw);
        let digest = sha(&raw);
        for roles in bases(k) {
            let mut corrupt = pieces.clone();
            corrupt[roles[0]][0] ^= 0x40;
            let view = sliced(&corrupt, &roles, 0, pieces[0].len());
            assert!(decode(k, &view, 0..len, len, &digest).is_none());
        }
    }
}

#[test]
fn the_digest_covers_only_the_selected_span() {
    let k = 4;
    let raw = payload(13, 0x0f);
    let pieces = media(k, &raw);
    let roles: Vec<usize> = (0..k).collect();
    let span = 3..11;
    let first = span.start / k;
    let n = span.end.div_ceil(k) - first;
    let view = sliced(&pieces, &roles, first, n);
    assert!(decode(k, &view, span.clone(), 13, &sha(&raw)).is_none());
    let digest = sha(&raw[span.clone()]);
    assert_eq!(
        decode(k, &view, span.clone(), 13, &digest).as_deref(),
        Some(&raw[span])
    );
}

#[test]
fn a_healthy_systematic_set_ignores_parity() {
    for k in 2..=4 {
        let raw = payload(11, 0x42);
        let mut pieces = media(k, &raw);
        for piece in pieces.iter_mut().skip(k) {
            for byte in piece.iter_mut() {
                *byte ^= 0xa5;
            }
        }
        let digest = sha(&raw);
        let systematic: Vec<usize> = (0..k).collect();
        let view = sliced(&pieces, &systematic, 0, pieces[0].len());
        assert_eq!(
            decode(k, &view, 0..11, 11, &digest).as_deref(),
            Some(&raw[..])
        );
    }
}

#[test]
fn malformed_parameters_fail_closed() {
    let k = 3;
    let raw = payload(9, 0x01);
    let pieces = media(k, &raw);
    let n = pieces[0].len();
    let digest = sha(&raw);
    let good: Vec<(usize, &[u8])> = (0..k).map(|r| (r, &pieces[r][..])).collect();
    assert!(decode(k, &good, 0..9, 9, &digest).is_some());

    for bad in [0, 1, 5, 6, usize::MAX] {
        assert!(decode(bad, &good, 0..9, 9, &digest).is_none(), "k={bad}");
    }
    let mut roles = good.clone();
    roles[2].0 = k + 2;
    assert!(decode(k, &roles, 0..9, 9, &digest).is_none());
    let duplicated = [
        (0, &pieces[0][..]),
        (0, &pieces[1][..]),
        (1, &pieces[2][..]),
    ];
    assert!(decode(k, &duplicated, 0..9, 9, &digest).is_none());
    assert!(decode(k, &good[..2], 0..9, 9, &digest).is_none());
    let extra = [
        (0, &pieces[0][..]),
        (1, &pieces[1][..]),
        (2, &pieces[2][..]),
        (3, &pieces[3][..]),
    ];
    assert!(decode(k, &extra, 0..9, 9, &digest).is_none());

    let short = [
        (0, &pieces[0][..n - 1]),
        (1, &pieces[1][..n - 1]),
        (2, &pieces[2][..n - 1]),
    ];
    assert!(decode(k, &short, 0..9, 9, &digest).is_none());
    let long = [
        (0, &pieces[0][..2]),
        (1, &pieces[1][..2]),
        (2, &pieces[2][..2]),
    ];
    assert!(decode(k, &long, 0..1, 9, &sha(&raw[..1])).is_none());
    let one = [
        (0, &pieces[0][..1]),
        (1, &pieces[1][..1]),
        (2, &pieces[2][..1]),
    ];
    assert_eq!(
        decode(k, &one, 0..1, 9, &sha(&raw[..1])).as_deref(),
        Some(&raw[..1])
    );

    for (start, end) in [(3, 3), (5, 4), (0, 10), (9, 10), (10, 9)] {
        assert!(
            decode(k, &good, start..end, 9, &digest).is_none(),
            "{start}..{end}"
        );
    }
    assert!(decode(k, &good, 0..9, 9, &digest[..31]).is_none());
    assert!(decode(k, &good, 0..9, 9, &[0u8; 32]).is_none());
    assert!(decode(k, &good, 0..0, 0, &sha(&[])).is_none());
}

#[test]
fn outside_roles_cannot_alias_the_last_parity_row() {
    let raw = b"one verified range";
    for k in 2..=3 {
        let shards: Vec<_> = (0..k + 2).map(|j| encode(k, j, raw)).collect();
        let mut pieces: Vec<_> = (0..k - 1).map(|i| (i, shards[i].as_slice())).collect();
        pieces.push((k + 2, shards[k + 1].as_slice()));
        assert!(decode(k, &pieces, 0..raw.len(), raw.len(), &sha(raw)).is_none());
    }
}

#[test]
fn an_empty_range_has_empty_pieces() {
    for k in 2..=4 {
        for role in 0..k + 2 {
            assert!(encode(k, role, &[]).is_empty());
        }
    }
}

#[test]
#[should_panic(expected = "code width")]
fn encode_rejects_an_invalid_width() {
    let _ = encode(5, 0, &[0]);
}

#[test]
#[should_panic(expected = "code role")]
fn encode_rejects_an_invalid_role() {
    let _ = encode(2, 4, &[0]);
}
