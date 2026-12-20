//! Deterministic per-group signature filters and adaptive width selection.
use super::*;
use sha2::{Digest, Sha256};
#[cfg(test)]
use std::collections::BTreeSet;

const GROUPS: usize = 8;
const ADAPTIVE_CAP: usize = 1536;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    Scan,
    Eight,
    Twelve,
    Sixteen,
    Adaptive,
}

impl Policy {
    pub fn code(self) -> u8 {
        match self {
            Self::Scan => 0,
            Self::Eight => 8,
            Self::Twelve => 12,
            Self::Sixteen => 16,
            Self::Adaptive => 255,
        }
    }
}

#[derive(Clone)]
pub(super) struct Filter {
    widths: [u8; GROUPS],
    signatures: [Vec<u16>; GROUPS],
    filtered: [bool; GROUPS],
}

#[derive(Clone)]
struct WidthChoice {
    width: u8,
    bytes: usize,
    cost: u128,
    signatures: Vec<u16>,
    filtered: bool,
}

pub(super) fn fingerprint(term: &str) -> u16 {
    let digest = if term.bytes().any(|b| b.is_ascii_uppercase()) {
        Sha256::digest(term.to_ascii_lowercase().as_bytes())
    } else {
        Sha256::digest(term.as_bytes())
    };
    u16::from_be_bytes([digest[0], digest[1]])
}

fn truncate(value: u16, width: u8) -> u16 {
    match width {
        0 => 0,
        8 | 12 | 16 => value >> (16 - width),
        _ => unreachable!("filter width"),
    }
}

fn at_width(full: &[u16], width: u8) -> Vec<u16> {
    if width == 0 {
        return Vec::new();
    }
    let mut values: Vec<u16> = Vec::with_capacity(full.len());
    for &value in full {
        let truncated = truncate(value, width);
        if values.last().copied() != Some(truncated) {
            values.push(truncated);
        }
    }
    values
}

fn packed_len(count: usize, width: u8) -> usize {
    if width == 0 {
        0
    } else {
        (count * usize::from(width)).div_ceil(8)
    }
}

fn check_count(count: usize) -> Result<()> {
    if count > usize::from(u16::MAX) {
        Err(Failure::Limit)
    } else {
        Ok(())
    }
}

fn pack(values: &[u16], width: u8) -> Vec<u8> {
    if width == 0 || values.is_empty() {
        return Vec::new();
    }
    let mut out = vec![0u8; packed_len(values.len(), width)];
    let mut bit = 0usize;
    for &value in values {
        for offset in (0..width).rev() {
            if (value >> offset) & 1 != 0 {
                out[bit / 8] |= 1 << (7 - bit % 8);
            }
            bit += 1;
        }
    }
    out
}

fn fixed(width: u8, cap: usize, documents: &[Vec<u16>; GROUPS]) -> Result<Filter> {
    let mut widths = [0u8; GROUPS];
    let mut signatures: [Vec<u16>; GROUPS] = std::array::from_fn(|_| Vec::new());
    let mut total = 0usize;
    for i in 0..GROUPS {
        if documents[i].is_empty() {
            continue;
        }
        let values = at_width(&documents[i], width);
        check_count(values.len())?;
        total = total
            .checked_add(packed_len(values.len(), width))
            .ok_or(Failure::Limit)?;
        if total > cap {
            return Err(Failure::Limit);
        }
        widths[i] = width;
        signatures[i] = values;
    }
    Ok(Filter {
        widths,
        signatures,
        filtered: [true; GROUPS],
    })
}

fn choose(options: &[Vec<WidthChoice>; GROUPS]) -> Result<[u8; GROUPS]> {
    let mut frontier = vec![(0usize, 0u128, [0; GROUPS])];
    for (i, choices) in options.iter().enumerate() {
        let mut next = Vec::with_capacity(frontier.len() * choices.len());
        for (size, cost, widths) in frontier {
            for choice in choices {
                if size + choice.bytes > ADAPTIVE_CAP {
                    continue;
                }
                let mut candidate = widths;
                candidate[i] = choice.width;
                next.push((size + choice.bytes, cost + choice.cost, candidate));
            }
        }
        // A cheaper prefix using no more bytes dominates every continuation.
        next.sort_unstable();
        let mut best = u128::MAX;
        next.retain(|&(_, cost, _)| {
            let keep = cost < best;
            best = best.min(cost);
            keep
        });
        frontier = next;
    }
    frontier.last().map(|row| row.2).ok_or(Failure::Invalid)
}

fn adaptive(documents: &[Vec<u16>; GROUPS], costs: [usize; GROUPS]) -> Result<Filter> {
    let mut options: [Vec<WidthChoice>; GROUPS] = std::array::from_fn(|_| Vec::new());
    for i in 0..GROUPS {
        if documents[i].is_empty() {
            options[i].push(WidthChoice {
                width: 0,
                bytes: 0,
                cost: 0,
                signatures: Vec::new(),
                filtered: true,
            });
            continue;
        }
        let cost = costs[i] as u128;
        options[i].push(WidthChoice {
            width: 0,
            bytes: 0,
            cost: cost * 65_536,
            signatures: Vec::new(),
            filtered: false,
        });
        for width in [8u8, 12, 16] {
            let values = at_width(&documents[i], width);
            let bytes = packed_len(values.len(), width);
            if bytes > ADAPTIVE_CAP {
                continue;
            }
            let factor = 1u128 << (16 - u32::from(width));
            options[i].push(WidthChoice {
                width,
                bytes,
                cost: cost * values.len() as u128 * factor,
                signatures: values,
                filtered: true,
            });
        }
    }
    let widths = choose(&options)?;
    let mut signatures: [Vec<u16>; GROUPS] = std::array::from_fn(|_| Vec::new());
    let mut filtered = [false; GROUPS];
    for i in 0..GROUPS {
        let option = options[i]
            .iter()
            .find(|option| option.width == widths[i])
            .ok_or(Failure::Invalid)?;
        signatures[i] = option.signatures.clone();
        filtered[i] = option.filtered;
    }
    Ok(Filter {
        widths,
        signatures,
        filtered,
    })
}

impl Filter {
    pub(super) fn build(
        mode: Policy,
        documents: &[Vec<String>; GROUPS],
        costs: [usize; GROUPS],
    ) -> Result<Self> {
        let groups = documents.each_ref().map(|terms| {
            if mode == Policy::Scan {
                return vec![];
            }
            let mut full: Vec<_> = terms.iter().map(|word| fingerprint(word)).collect();
            full.sort_unstable();
            full.dedup();
            full
        });
        Self::from_sorted(mode, &groups, costs)
    }

    pub(super) fn from_sorted(
        mode: Policy,
        documents: &[Vec<u16>; GROUPS],
        costs: [usize; GROUPS],
    ) -> Result<Self> {
        require(documents.iter().all(|d| d.windows(2).all(|w| w[0] < w[1])))?;
        match mode {
            Policy::Scan => Ok(Self {
                widths: [0; GROUPS],
                signatures: std::array::from_fn(|_| Vec::new()),
                filtered: [false; GROUPS],
            }),
            Policy::Eight => fixed(8, 1024, documents),
            Policy::Twelve => fixed(12, 1536, documents),
            Policy::Sixteen => fixed(16, 2048, documents),
            Policy::Adaptive => adaptive(documents, costs),
        }
    }

    pub(super) fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for i in 0..GROUPS {
            let width = self.widths[i];
            let count = if width == 0 {
                0
            } else {
                self.signatures[i].len()
            };
            out.push(width);
            out.extend_from_slice(&(count as u16).to_be_bytes());
            if width != 0 && count != 0 {
                out.extend_from_slice(&pack(&self.signatures[i], width));
            }
        }
        out
    }

    pub(super) fn widths(&self) -> [u8; GROUPS] {
        self.widths
    }

    pub(super) fn may_match(&self, i: usize, terms: &[String]) -> Result<bool> {
        if i >= GROUPS {
            return Err(Failure::Invalid);
        }
        if !self.filtered[i] {
            return Ok(true);
        }
        let width = self.widths[i];
        for term in terms {
            let value = truncate(fingerprint(term), width);
            if self.signatures[i].binary_search(&value).is_err() {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
