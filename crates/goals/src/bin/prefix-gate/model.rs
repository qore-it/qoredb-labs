//! Deterministic 100,000-byte bulk bodies, `k`-stripe content commitments and
//! the issuer's independent expectations. Owners are trusted; a 32-byte
//! receipt is an observation bound to its body, not a signature.

use sha2::{Digest, Sha256};
use std::{fmt::Write as _, ops::Range, sync::Arc};

pub const BODY_LEN: usize = 100_000;
pub const WIDTHS: [usize; 4] = [1, 2, 4, 8];
pub const GENERATIONS: u32 = 32;
pub const OWNERS: usize = 2;
pub const WORKERS: usize = OWNERS * WIDTHS[3];
/// Frozen optimistic bulk-preparation boundary from `prefix-stripes.md`.
pub const BOUNDARY_NS: u64 = 25_600;

pub type Digest32 = [u8; 32];
pub type Bodies = Arc<Vec<Vec<u8>>>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Scope {
    pub k: u32,
    pub generation: u32,
    pub position: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reject {
    Slot(u32),
    Duplicate(u32),
    Absent(u32),
    Binding(u32),
}

impl Reject {
    pub fn code(self) -> &'static str {
        match self {
            Self::Slot(_) => "slot",
            Self::Duplicate(_) => "duplicate",
            Self::Absent(_) => "absent",
            Self::Binding(_) => "binding",
        }
    }

    pub fn slot(self) -> u32 {
        match self {
            Self::Slot(slot) | Self::Duplicate(slot) | Self::Absent(slot) | Self::Binding(slot) => {
                slot
            }
        }
    }
}

pub type Decision<T> = Result<T, Reject>;

#[derive(Clone, Copy, Debug)]
pub struct Delivery {
    pub slot: u32,
    pub receipt: Digest32,
}

pub fn width(generation: u32, slot: u32) -> usize {
    WIDTHS[((generation + slot) % WIDTHS.len() as u32) as usize]
}

pub fn position(generation: u32, slot: u32) -> u32 {
    4 * generation + slot
}

/// One warmup generation (0) and 31 timed generations, rotating width order.
pub fn schedule() -> impl Iterator<Item = Scope> {
    (0..GENERATIONS).flat_map(|generation| {
        (0..WIDTHS.len() as u32).map(move |slot| Scope {
            k: width(generation, slot) as u32,
            generation,
            position: position(generation, slot),
        })
    })
}

pub fn body(generation: u32) -> Vec<u8> {
    let mut bytes = vec![0u8; BODY_LEN];
    let mut state =
        0x9e37_79b9_7f4a_7c15_u64 ^ u64::from(generation).wrapping_mul(0x2545_f491_4f6c_dd1d);
    for chunk in bytes.chunks_mut(8) {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let word = state.to_le_bytes();
        let len = chunk.len();
        chunk.copy_from_slice(&word[..len]);
    }
    bytes[..4].copy_from_slice(&generation.to_le_bytes());
    bytes
}

/// Near-equal disjoint stripes of the length actually presented. An index at or
/// past `k` yields the empty range at the end, never an out-of-bounds slice.
pub fn stripe_range(len: usize, k: usize, index: usize) -> Range<usize> {
    (len * index / k).min(len)..(len * (index + 1) / k).min(len)
}

pub fn content_digest(bytes: &[u8]) -> Digest32 {
    let mut hash = Sha256::new();
    hash.update(b"qoredb-prefix/stripe/v1\0");
    hash.update(bytes);
    hash.finalize().into()
}

fn seal(scope: Scope, owner: usize, index: usize, len: usize, content: Digest32) -> Digest32 {
    let mut hash = Sha256::new();
    hash.update(b"qoredb-prefix/receipt/v1\0");
    hash.update(scope.k.to_le_bytes());
    hash.update(scope.generation.to_le_bytes());
    hash.update(scope.position.to_le_bytes());
    hash.update((owner as u32).to_le_bytes());
    hash.update((index as u32).to_le_bytes());
    hash.update((len as u32).to_le_bytes());
    hash.update(content);
    hash.finalize().into()
}

/// The receipt one owner returns for its own stripe of the bytes it holds.
pub fn receipt(scope: Scope, owner: usize, index: usize, body: &[u8]) -> Digest32 {
    let stripe = &body[stripe_range(body.len(), scope.k as usize, index)];
    seal(scope, owner, index, stripe.len(), content_digest(stripe))
}

/// The issuer's own commitments: `2k` receipts in `owner, stripe` slot order.
pub fn expect(scope: Scope, trusted: &[u8]) -> Vec<Digest32> {
    let k = scope.k as usize;
    let mut stripes = Vec::with_capacity(k);
    for index in 0..k {
        let range = stripe_range(trusted.len(), k, index);
        stripes.push((range.len(), content_digest(&trusted[range])));
    }
    let mut receipts = Vec::with_capacity(OWNERS * k);
    for owner in 0..OWNERS {
        for (index, &(len, content)) in stripes.iter().enumerate() {
            receipts.push(seal(scope, owner, index, len, content));
        }
    }
    receipts
}

/// Arrival order is irrelevant; every logical slot must arrive exactly once and
/// carry the receipt the issuer computed for that slot.
pub fn authenticate(expected: &[Digest32], deliveries: &[Delivery]) -> Decision<()> {
    let mut seen = vec![false; expected.len()];
    for delivery in deliveries {
        let slot = delivery.slot as usize;
        if slot >= expected.len() {
            return Err(Reject::Slot(delivery.slot));
        }
        if seen[slot] {
            return Err(Reject::Duplicate(delivery.slot));
        }
        seen[slot] = true;
    }
    if let Some(slot) = seen.iter().position(|filled| !filled) {
        return Err(Reject::Absent(slot as u32));
    }
    for delivery in deliveries {
        if delivery.receipt != expected[delivery.slot as usize] {
            return Err(Reject::Binding(delivery.slot));
        }
    }
    Ok(())
}

pub fn hex(digest: &Digest32) -> String {
    let mut out = String::with_capacity(64);
    for byte in digest {
        write!(out, "{byte:02x}").expect("writing to String cannot fail");
    }
    out
}

pub fn body_digest(body: &[u8]) -> String {
    let mut hash = Sha256::new();
    hash.update(b"qoredb-prefix/body/v1\0");
    hash.update(body);
    hex(&hash.finalize().into())
}

pub fn receipts_digest(receipts: &[Digest32]) -> String {
    let mut hash = Sha256::new();
    hash.update(b"qoredb-prefix/receipts/v1\0");
    for receipt in receipts {
        hash.update(receipt);
    }
    hex(&hash.finalize().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_rotates_widths_in_frozen_order() {
        let scopes: Vec<Scope> = schedule().collect();
        assert_eq!(scopes.len(), GENERATIONS as usize * WIDTHS.len());
        for (index, scope) in scopes.iter().enumerate() {
            let generation = (index / WIDTHS.len()) as u32;
            let slot = (index % WIDTHS.len()) as u32;
            assert_eq!(scope.generation, generation);
            assert_eq!(scope.position, 4 * generation + slot);
            assert_eq!(scope.k as usize, WIDTHS[((generation + slot) % 4) as usize]);
        }
        for k in WIDTHS {
            assert_eq!(
                scopes.iter().filter(|scope| scope.k as usize == k).count(),
                32
            );
        }
    }

    #[test]
    fn bodies_are_generation_bound() {
        let first = body(1);
        assert_eq!(first, body(1));
        assert_eq!(first.len(), BODY_LEN);
        assert_ne!(first, body(2));
        assert_ne!(body_digest(&first), body_digest(&body(2)));
    }

    #[test]
    fn stripes_partition_every_body() {
        for k in WIDTHS {
            let mut next = 0;
            for index in 0..k {
                let range = stripe_range(BODY_LEN, k, index);
                assert_eq!(range.start, next);
                assert!(range.end > range.start);
                assert!(range.len() <= BODY_LEN.div_ceil(k));
                next = range.end;
            }
            assert_eq!(next, BODY_LEN);
            assert_eq!(stripe_range(BODY_LEN, k, k).len(), 0);
        }
    }

    #[test]
    fn issuer_expectations_match_worker_receipts() {
        let scope = Scope {
            k: 4,
            generation: 3,
            position: 12,
        };
        let trusted = body(3);
        let expected = expect(scope, &trusted);
        assert_eq!(expected.len(), 2 * 4);
        let receipts: Vec<Digest32> = (0..8)
            .map(|slot| receipt(scope, slot / 4, slot % 4, &trusted))
            .collect();
        assert_eq!(expected, receipts);
        assert_eq!(receipts_digest(&expected), receipts_digest(&receipts));
        let arrivals: Vec<Delivery> = receipts
            .iter()
            .enumerate()
            .map(|(slot, value)| Delivery {
                slot: slot as u32,
                receipt: *value,
            })
            .collect();
        assert_eq!(authenticate(&expected, &arrivals), Ok(()));
    }

    #[test]
    fn authenticator_rejects_each_fault_by_slot() {
        let scope = Scope {
            k: 1,
            generation: 5,
            position: 20,
        };
        let trusted = body(5);
        let expected = expect(scope, &trusted);
        let honest: Vec<Delivery> = (0..2)
            .map(|slot| Delivery {
                slot,
                receipt: receipt(scope, slot as usize, 0, &trusted),
            })
            .collect();
        let mut duplicate = honest.clone();
        duplicate.push(honest[0]);
        let mut absent = honest.clone();
        absent.remove(1);
        let mut foreign = honest.clone();
        foreign.push(Delivery {
            slot: 2,
            receipt: honest[0].receipt,
        });
        let mut reordered = honest.clone();
        reordered.swap(0, 1);
        let misplaced: Vec<Delivery> = (0..2)
            .map(|slot: u32| Delivery {
                slot,
                receipt: honest[(1 - slot) as usize].receipt,
            })
            .collect();
        let stale = expect(scope, &body(4));
        let stale_arrivals: Vec<Delivery> = (0..2)
            .map(|slot| Delivery {
                slot,
                receipt: stale[slot as usize],
            })
            .collect();
        assert_eq!(authenticate(&expected, &reordered), Ok(()));
        for (deliveries, expected_code) in [
            (duplicate, Reject::Duplicate(0)),
            (absent, Reject::Absent(1)),
            (foreign, Reject::Slot(2)),
            (misplaced, Reject::Binding(0)),
            (stale_arrivals, Reject::Binding(0)),
        ] {
            assert_eq!(authenticate(&expected, &deliveries), Err(expected_code));
        }
    }
}
