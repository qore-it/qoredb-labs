//! Four coded groups over every externally routed object: even bytes (A),
//! zero-padded odd bytes (B), their xor (P) and the GF(256) xtime combination
//! (Q). Any two surviving groups reconstruct one object; every verified pair
//! and every rewrite is charged.
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

/// The eight real slot directories the caller must provision.
pub(crate) const MEMBERS: u8 = 8;
/// Coded groups; role `i` of one object lives in group `(digest[0] + i) % 4`.
pub(crate) const GROUPS: u8 = 4;
/// Pieces written for every routed object.
pub(crate) const ROLES: u8 = 4;
/// Offline page bounds of `repair-code`.
#[cfg(test)]
pub(crate) const PAGE_MIN: u64 = 1;
#[cfg(test)]
pub(crate) const PAGE_DEFAULT: u64 = 32;
pub(crate) const PAGE_MAX: u64 = 256;
/// Largest external object the binding accepts.
pub(crate) const OBJECT_MAX: u64 = 9 * 1024 * 1024;
/// Largest single coded piece.
pub(crate) const PIECE_MAX: u64 = OBJECT_MAX.div_ceil(2);

/// Bytes of one coded piece for an object of `len` bytes.
pub(crate) fn piece(len: u64) -> u64 {
    len.div_ceil(2)
}

/// The group of role `role` for one whole-object digest.
pub(crate) fn group(digest: &[u8; 32], role: u8) -> u8 {
    digest[0].wrapping_add(role) % GROUPS
}

/// The slot of one group: `2*g + ((digest[1] >> g) & 1)`.
pub(crate) fn slot(digest: &[u8; 32], group: u8) -> u8 {
    group.saturating_mul(2) + ((digest[1] >> group) & 1)
}

/// The slot holding role `role` of one object.
pub(crate) fn role_slot(digest: &[u8; 32], role: u8) -> u8 {
    slot(digest, group(digest, role))
}

/// Multiply by x in GF(256) with the 0x11d reduction polynomial.
pub(crate) fn xtime(byte: u8) -> u8 {
    (byte << 1) ^ if byte & 0x80 == 0 { 0 } else { 0x1d }
}

/// Divide by x in the same field: the inverse of [`xtime`].
pub(crate) fn unxtime(byte: u8) -> u8 {
    (byte >> 1) ^ if byte & 1 == 0 { 0 } else { 0x8e }
}

/// Carry-less field multiplication.
pub(crate) fn multiply(mut left: u8, mut right: u8) -> u8 {
    let mut product = 0u8;
    for _ in 0..8 {
        if right & 1 != 0 {
            product ^= left;
        }
        let carry = left & 0x80 != 0;
        left <<= 1;
        if carry {
            left ^= 0x1d;
        }
        right >>= 1;
    }
    product
}

/// The field inverse of a nonzero byte.
pub(crate) fn inverse(byte: u8) -> Option<u8> {
    if byte == 0 {
        return None;
    }
    let mut result = 1u8;
    for _ in 0..254 {
        result = multiply(result, byte);
    }
    Some(result)
}

/// Even bytes (A) and zero-padded odd bytes (B) of one object.
pub(crate) fn split(object: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let mut even = Vec::with_capacity(piece(object.len() as u64) as usize);
    let mut odd = Vec::with_capacity(even.capacity());
    for pair in object.chunks(2) {
        even.push(pair[0]);
        odd.push(pair.get(1).copied().unwrap_or(0));
    }
    (even, odd)
}

/// The four pieces in role order: A, B, P = A^B, Q = A^x*B.
pub(crate) fn encode(object: &[u8]) -> [Vec<u8>; 4] {
    let (even, odd) = split(object);
    let p = even.iter().zip(&odd).map(|(a, b)| a ^ b).collect();
    let q = even.iter().zip(&odd).map(|(a, b)| a ^ xtime(*b)).collect();
    [even, odd, p, q]
}

/// Rebuild A and B from any two distinct roles of the same half-span.
pub(crate) fn pair(role_a: u8, a: &[u8], role_b: u8, b: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    if role_a == role_b || role_a >= ROLES || role_b >= ROLES || a.len() != b.len() {
        return None;
    }
    let (low, low_piece, high, high_piece) = if role_a < role_b {
        (role_a, a, role_b, b)
    } else {
        (role_b, b, role_a, a)
    };
    let factor = inverse(0x03)?;
    let mut even = Vec::with_capacity(low_piece.len());
    let mut odd = Vec::with_capacity(low_piece.len());
    for (&x, &y) in low_piece.iter().zip(high_piece) {
        let (even_byte, odd_byte) = match (low, high) {
            (0, 1) => (x, y),
            (0, 2) => (x, x ^ y),
            (0, 3) => (x, unxtime(x ^ y)),
            (1, 2) => (x ^ y, x),
            (1, 3) => (xtime(x) ^ y, x),
            _ => {
                let odd_byte = multiply(x ^ y, factor);
                (x ^ odd_byte, odd_byte)
            }
        };
        even.push(even_byte);
        odd.push(odd_byte);
    }
    Some((even, odd))
}

/// Half-span `[floor(lo/2), ceil(hi/2))` read from every piece.
pub(crate) fn span(lo: u64, hi: u64) -> Option<(u64, u64)> {
    (lo < hi).then(|| (lo / 2, piece(hi)))
}

/// With roles `low` and `high` absent, how many absent pieces are consulted
/// before the first two survivors verify one object?
pub(crate) fn consulted(low: u8, high: u8) -> Option<u64> {
    if low >= ROLES || high >= ROLES || low == high {
        return None;
    }
    let surviving: Vec<u8> = (0..ROLES)
        .filter(|role| *role != low && *role != high)
        .collect();
    let second = *surviving.get(1)?;
    Some([low, high].iter().filter(|role| **role <= second).count() as u64)
}

/// The absent pieces consulted by all six two-group losses, per object.
pub(crate) fn loss_consulted() -> u64 {
    (0..ROLES)
        .flat_map(|low| (low + 1..ROLES).map(move |high| (low, high)))
        .filter_map(|(low, high)| consulted(low, high))
        .sum()
}

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent coded groups: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

fn prefix(
    head: u64,
    external_through: u64,
    external_ranges: u64,
    external_bytes: u64,
) -> Result<(), GoalError> {
    ensure(
        external_through <= head
            && external_ranges <= external_through
            && external_through.div_ceil(256) <= external_ranges
            && (external_through == 0) == (external_bytes == 0),
        "the external prefix exceeds the head or its range count",
    )
}

/// Groups whose two slots are both available.
fn complete(mask: u8) -> usize {
    (0..GROUPS)
        .filter(|group| (mask >> (2 * group)) & 3 == 3)
        .count()
}

/// One flat `tier_code` reply. All counters are since this bind; startup
/// provisioning is excluded.
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Status {
    pub store_id: [u8; 16],
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub enabled: bool,
    pub available_mask: u8,
    pub shards: u8,
    pub shard_reads: u64,
    pub missing: u64,
    pub invalid_lengths: u64,
    pub pair_checks: u64,
    pub pair_rejections: u64,
    pub verified_reads: u64,
    pub read_bytes: u64,
    pub slot_read_bytes: [u64; 8],
    pub created: u64,
    pub reused: u64,
    pub written_bytes: u64,
    pub readback_bytes: u64,
}

impl Status {
    pub(crate) fn parse(value: serde_json::Value) -> Result<Self, GoalError> {
        let fields = value
            .as_object()
            .ok_or_else(|| invalid("reply is not an object"))?
            .len();
        if fields != 20 {
            return Err(invalid("reply does not carry the 20 documented fields"));
        }
        let status: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("reply shape is wrong: {error}")))?;
        status.check()?;
        Ok(status)
    }

    pub(crate) fn check(&self) -> Result<(), GoalError> {
        prefix(
            self.head,
            self.external_through,
            self.external_ranges,
            self.external_bytes,
        )?;
        let counters = [
            self.shard_reads,
            self.missing,
            self.invalid_lengths,
            self.pair_checks,
            self.pair_rejections,
            self.verified_reads,
            self.read_bytes,
            self.created,
            self.reused,
            self.written_bytes,
            self.readback_bytes,
        ];
        if !self.enabled {
            return ensure(
                self.shards == 0
                    && self.available_mask == 0
                    && self.slot_read_bytes == [0; MEMBERS as usize]
                    && counters.iter().all(|n| *n == 0),
                "a disabled coded binding reported shards or charges",
            );
        }
        ensure(
            self.shards == ROLES && complete(self.available_mask) >= 2,
            "the available slots or shard count are out of range",
        )?;
        let mut spans = 0u64;
        for (slot, bytes) in self.slot_read_bytes.iter().enumerate() {
            ensure(
                *bytes == 0 || (self.available_mask >> slot) & 1 == 1,
                "a slot without a surviving shard was read",
            )?;
            spans = spans
                .checked_add(*bytes)
                .ok_or_else(|| invalid("slot spans overflow"))?;
        }
        ensure(
            spans == self.read_bytes,
            "read bytes are not the sum of the eight slot spans",
        )?;
        let probes = self
            .shard_reads
            .checked_add(self.missing)
            .and_then(|n| n.checked_add(self.invalid_lengths))
            .ok_or_else(|| invalid("probe count overflow"))?;
        ensure(
            self.verified_reads
                .checked_mul(2)
                .is_some_and(|n| n <= self.shard_reads)
                && probes <= self.verified_reads.saturating_mul(4),
            "expected two to four distinct coded pieces per verified object",
        )?;
        let pairs = self
            .shard_reads
            .checked_mul(self.shard_reads.saturating_sub(1))
            .map(|n| n / 2);
        ensure(
            self.pair_checks >= self.verified_reads && pairs.is_some_and(|n| self.pair_checks <= n),
            "pair checks exceed the pieces actually read",
        )?;
        ensure(
            self.pair_checks.checked_sub(self.pair_rejections) == Some(self.verified_reads)
                && self.pair_checks <= self.verified_reads.saturating_mul(6),
            "accepted and rejected pairs disagree with the verified reads",
        )?;
        ensure(
            self.read_bytes >= self.shard_reads
                && self.read_bytes <= self.shard_reads.saturating_mul(PIECE_MAX),
            "read bytes do not follow the pieces actually read",
        )?;
        let copies = self
            .created
            .checked_add(self.reused)
            .ok_or_else(|| invalid("copy count overflow"))?;
        ensure(
            copies
                <= self
                    .external_ranges
                    .saturating_add(1)
                    .saturating_mul(u64::from(ROLES))
                && self.written_bytes <= self.created.saturating_mul(PIECE_MAX)
                && self.readback_bytes >= self.written_bytes
                && self.readback_bytes >= copies
                && self.readback_bytes <= copies.saturating_mul(PIECE_MAX)
                && (self.created == 0) == (self.written_bytes == 0),
            "copy creation or its write and read-back charges disagree",
        )
    }

    /// The reply must name the store the checks opened.
    pub(crate) fn bound(&self, store: [u8; 16]) -> Result<(), GoalError> {
        ensure(self.store_id == store, "coded status names another store")
    }

    /// Every group of the pool is present.
    pub(crate) fn whole(&self) -> Result<(), GoalError> {
        ensure(
            self.enabled && self.available_mask == 0xff && self.shards == ROLES,
            "a complete coded binding does not report eight slots and four shards",
        )
    }

    /// The exact piece spans this object's role was charged at.
    pub(crate) fn slot_span(&self, digest: &[u8; 32], role: u8) -> u64 {
        self.slot_read_bytes[usize::from(role_slot(digest, role))]
    }
}

mod observation;
mod repair;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use observation::fixture;
pub(crate) use observation::{Observation, validate, validate_recorded};
pub(crate) use repair::Repair;

/// The page width bound of the offline command.
#[cfg(test)]
pub(crate) fn page(checked: u64) -> bool {
    (PAGE_MIN..=PAGE_MAX).contains(&checked)
}
