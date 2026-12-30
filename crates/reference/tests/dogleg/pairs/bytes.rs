//! Deterministic 512 B stripes, physical role bytes and reconstruction.
use super::{LINES, SECTOR_BYTES, STRIPES, SYMBOLS};

pub(super) type Sector = [u8; SECTOR_BYTES];
pub(super) type SourceStripes = [[Sector; SYMBOLS]; STRIPES];

pub(super) fn generate_sources(direction: usize, line_index: usize) -> SourceStripes {
    let base = direction * LINES + line_index;
    std::array::from_fn(|stripe| {
        std::array::from_fn(|symbol| {
            let seed = (base * STRIPES + stripe) * SYMBOLS + symbol;
            let mut bytes = [0u8; SECTOR_BYTES];
            bytes[0] = (seed & 0xff) as u8;
            bytes[1] = ((seed >> 8) & 0xff) as u8;
            for (offset, byte) in bytes.iter_mut().enumerate().skip(2) {
                *byte = ((seed * 73 + offset * 29 + symbol * 17 + stripe * 31 + base * 13 + 0x5a)
                    % 251) as u8;
            }
            bytes
        })
    })
}

fn xor3(a: &Sector, b: &Sector, c: &Sector) -> Sector {
    let mut out = [0u8; SECTOR_BYTES];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = a[i] ^ b[i] ^ c[i];
    }
    out
}

#[derive(Clone, Copy)]
pub(super) struct StripeSpec {
    pub(super) parity: usize,
    pub(super) pairs: [[usize; 2]; SYMBOLS],
}

fn triangle(parity: usize, rotation: usize) -> StripeSpec {
    let mut vertices = [0usize; 3];
    let mut next = 0;
    for pos in 0..4 {
        if pos != parity {
            vertices[next] = pos;
            next += 1;
        }
    }
    let edges = [
        [vertices[0], vertices[1]],
        [vertices[1], vertices[2]],
        [vertices[2], vertices[0]],
    ];
    let pairs = std::array::from_fn(|symbol| edges[(symbol + rotation) % SYMBOLS]);
    StripeSpec { parity, pairs }
}

#[derive(Clone)]
pub(super) struct StoredStripe {
    pub(super) spec: StripeSpec,
    pub(super) parity: Option<Sector>,
    pub(super) copies: [[Option<Sector>; 2]; SYMBOLS],
}

#[derive(Clone)]
pub(super) struct LineStore {
    pub(super) stripes: [StoredStripe; STRIPES],
}

pub(super) fn build_store(sources: &SourceStripes, parity: usize, offset: bool) -> LineStore {
    let stripes = std::array::from_fn(|stripe| {
        let spec = triangle(parity, usize::from(stripe != 0 && offset));
        let src = &sources[stripe];
        StoredStripe {
            spec,
            parity: Some(xor3(&src[0], &src[1], &src[2])),
            copies: std::array::from_fn(|symbol| [Some(src[symbol]), Some(src[symbol])]),
        }
    });
    LineStore { stripes }
}

impl LineStore {
    pub(super) fn stored_by_site(&self) -> [usize; 4] {
        let mut counts = [0usize; 4];
        for stripe in &self.stripes {
            if stripe.parity.is_some() {
                counts[stripe.spec.parity] += 1;
            }
            for symbol in 0..SYMBOLS {
                for copy in 0..2 {
                    if stripe.copies[symbol][copy].is_some() {
                        counts[stripe.spec.pairs[symbol][copy]] += 1;
                    }
                }
            }
        }
        counts
    }
}

pub(super) struct Read {
    pub(super) bytes: Sector,
    pub(super) sectors: usize,
    pub(super) sites: u8,
}

pub(super) fn access(
    store: &LineStore,
    stripe_index: usize,
    symbol: usize,
    lost: u8,
) -> Option<Read> {
    let stripe = &store.stripes[stripe_index];
    let pair = stripe.spec.pairs[symbol];
    let mut live_endpoint = false;
    for copy in 0..2 {
        let pos = pair[copy];
        if lost & (1 << pos) == 0 {
            live_endpoint = true;
            if let Some(bytes) = &stripe.copies[symbol][copy] {
                return Some(Read {
                    bytes: *bytes,
                    sectors: 1,
                    sites: 1 << pos,
                });
            }
        }
    }
    if live_endpoint {
        return None;
    }
    let parity_pos = stripe.spec.parity;
    if lost & (1 << parity_pos) != 0 {
        return None;
    }
    let parity = stripe.parity.as_ref()?;
    let mut bytes = *parity;
    let mut sectors = 1usize;
    let mut sites = 1u8 << parity_pos;
    for other in 0..SYMBOLS {
        if other == symbol {
            continue;
        }
        let mut found = None;
        for copy in 0..2 {
            let pos = stripe.spec.pairs[other][copy];
            if lost & (1 << pos) == 0
                && let Some(value) = &stripe.copies[other][copy]
            {
                found = Some((*value, pos));
                break;
            }
        }
        let (value, pos) = found?;
        for (slot, &byte) in bytes.iter_mut().zip(value.iter()) {
            *slot ^= byte;
        }
        sectors += 1;
        sites |= 1 << pos;
    }
    Some(Read {
        bytes,
        sectors,
        sites,
    })
}

pub(super) fn lost_mask(line: &[usize; 4], a: usize, b: usize) -> u8 {
    let mut mask = 0u8;
    for (pos, &site) in line.iter().enumerate() {
        if site == a || site == b {
            mask |= 1 << pos;
        }
    }
    mask
}

pub(super) fn pair_lost(store: &LineStore, stripe: usize, symbol: usize, lost: u8) -> bool {
    let pair = store.stripes[stripe].spec.pairs[symbol];
    let a = pair[0];
    let b = pair[1];
    lost & (1 << a) != 0 && lost & (1 << b) != 0
}
