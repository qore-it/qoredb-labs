//! Encode D071 per-transaction prefix filters and choose adaptive widths.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const WIDTHS: [u8; 4] = [0, 8, 12, 16];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct EncodedGroup {
    pub bits: u8,
    pub prefixes: Vec<u16>,
    pub packed: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Choice {
    pub bits: u8,
    pub cost: u128,
    pub packed: usize,
}

pub(super) fn prefix(term: &str, bits: u8) -> u16 {
    debug_assert!(bits <= 16);
    let digest = Sha256::digest(term.as_bytes());
    let high = u16::from_be_bytes([digest[0], digest[1]]);
    if bits == 0 { 0 } else { high >> (16 - bits) }
}

pub(super) fn prefixes(terms: &BTreeSet<String>, bits: u8) -> Vec<u16> {
    if bits == 0 {
        return Vec::new();
    }
    let values: BTreeSet<u16> = terms.iter().map(|term| prefix(term, bits)).collect();
    values.into_iter().collect()
}

fn pack_prefixes(values: &[u16], bits: u8) -> Vec<u8> {
    if bits == 0 || values.is_empty() {
        return Vec::new();
    }
    let total = values.len() * usize::from(bits);
    let mut out = vec![0u8; total.div_ceil(8)];
    let mut bit_pos = 0usize;
    for &value in values {
        for shift in (0..bits).rev() {
            if (value >> shift) & 1 != 0 {
                out[bit_pos >> 3] |= 1 << (7 - (bit_pos & 7));
            }
            bit_pos += 1;
        }
    }
    out
}

impl EncodedGroup {
    fn encode(terms: &BTreeSet<String>, bits: u8) -> Result<Self> {
        if bits == 0 || terms.is_empty() {
            return Ok(Self {
                bits: 0,
                prefixes: Vec::new(),
                packed: Vec::new(),
            });
        }
        let prefixes = prefixes(terms, bits);
        require(
            prefixes.len() <= usize::from(u16::MAX),
            "native filter prefix count overflow",
        )?;
        let packed = pack_prefixes(&prefixes, bits);
        Ok(Self {
            bits,
            prefixes,
            packed,
        })
    }

    pub(super) fn indicates(&self, terms: &BTreeSet<String>) -> bool {
        if self.bits == 0 {
            return true;
        }
        terms.iter().all(|term| {
            self.prefixes
                .binary_search(&prefix(term, self.bits))
                .is_ok()
        })
    }
}

fn walk(
    at: usize,
    packed: usize,
    cost: u128,
    options: &[Vec<Choice>],
    cap: usize,
    widths: &mut [u8; WIDTH],
    best: &mut Option<(u128, usize, [u8; WIDTH])>,
) {
    if at == WIDTH {
        let key = (cost, packed, *widths);
        if best.as_ref().is_none_or(|current| key < *current) {
            *best = Some(key);
        }
        return;
    }
    for choice in &options[at] {
        let Some(next_packed) = packed.checked_add(choice.packed) else {
            continue;
        };
        if next_packed > cap {
            continue;
        }
        let Some(next_cost) = cost.checked_add(choice.cost) else {
            continue;
        };
        widths[at] = choice.bits;
        walk(at + 1, next_packed, next_cost, options, cap, widths, best);
    }
}

pub(super) fn minimize(options: &[Vec<Choice>], cap: usize) -> Result<([u8; WIDTH], u128, usize)> {
    require(options.len() == WIDTH, "native filter option width differs")?;
    let mut widths = [0u8; WIDTH];
    let mut best = None;
    walk(0, 0, 0, options, cap, &mut widths, &mut best);
    let (cost, packed, widths) = best.ok_or_else(|| bad("native filter exceeds packed cap"))?;
    Ok((widths, cost, packed))
}

pub(super) fn build_groups(
    terms: &[&BTreeSet<String>],
    input_bytes: &[u64],
    mode: u8,
) -> Result<Vec<EncodedGroup>> {
    require(
        terms.len() == WIDTH && input_bytes.len() == WIDTH,
        "native filter width differs",
    )?;
    if mode == 255 {
        let mut options = Vec::with_capacity(WIDTH);
        for i in 0..WIDTH {
            if terms[i].is_empty() {
                options.push(vec![Choice {
                    bits: 0,
                    cost: 0,
                    packed: 0,
                }]);
                continue;
            }
            let mut choices = Vec::with_capacity(WIDTHS.len());
            for &bits in &WIDTHS {
                if bits == 0 {
                    choices.push(Choice {
                        bits: 0,
                        cost: u128::from(input_bytes[i]) * 65_536,
                        packed: 0,
                    });
                } else {
                    let prefixes = prefixes(terms[i], bits);
                    let packed = (prefixes.len() * usize::from(bits)).div_ceil(8);
                    let cost = u128::from(input_bytes[i])
                        * (prefixes.len() as u128)
                        * (1u128 << (16 - bits));
                    choices.push(Choice { bits, cost, packed });
                }
            }
            options.push(choices);
        }
        let (widths, _, _) = minimize(&options, 1536)?;
        return widths
            .iter()
            .enumerate()
            .map(|(i, &bits)| EncodedGroup::encode(terms[i], bits))
            .collect();
    }
    let (bits, cap) = match mode {
        0 => (0u8, 0usize),
        8 => (8u8, 1024usize),
        12 => (12u8, 1536usize),
        16 => (16u8, 2048usize),
        _ => return Err(bad("invalid native filter mode")),
    };
    let mut groups = Vec::with_capacity(WIDTH);
    let mut packed = 0usize;
    for term in terms.iter().copied() {
        let width = if term.is_empty() { 0 } else { bits };
        let group = EncodedGroup::encode(term, width)?;
        packed = packed
            .checked_add(group.packed.len())
            .ok_or_else(|| bad("native filter size overflow"))?;
        groups.push(group);
    }
    require(packed <= cap, "native filter exceeds packed cap")?;
    Ok(groups)
}

pub(super) fn encode_trailer(metadata: &[u8], groups: &[EncodedGroup]) -> Result<Vec<u8>> {
    require(groups.len() == WIDTH, "native trailer width differs")?;
    let mut out = Vec::with_capacity(metadata.len() + WIDTH * 3);
    out.extend_from_slice(metadata);
    for group in groups {
        let count = u16::try_from(group.prefixes.len())
            .map_err(|_| bad("native filter prefix count overflow"))?;
        require(
            group.bits == 0 || group.bits == 8 || group.bits == 12 || group.bits == 16,
            "invalid native group width",
        )?;
        require(
            group.bits != 0 || (count == 0 && group.packed.is_empty()),
            "invalid native scan group",
        )?;
        require(
            group.packed.len() == (usize::from(count) * usize::from(group.bits)).div_ceil(8),
            "native group packed size differs",
        )?;
        out.push(group.bits);
        out.extend_from_slice(&count.to_be_bytes());
        out.extend_from_slice(&group.packed);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::prefix;
    use sha2::{Digest, Sha256};

    #[test]
    fn high_bits_are_the_prefix_of_the_sha256_bytes() {
        let term = "alpha";
        let digest = Sha256::digest(term.as_bytes());
        assert_eq!(prefix(term, 8), u16::from(digest[0]));
        assert_eq!(
            prefix(term, 12),
            u16::from_be_bytes([digest[0], digest[1]]) >> 4
        );
        assert_eq!(prefix(term, 16), u16::from_be_bytes([digest[0], digest[1]]));
        assert_eq!(prefix(term, 0), 0);
    }
}
