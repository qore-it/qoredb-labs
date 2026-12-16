//! The verified individual-file control: the exact four coded rows of the
//! existing 4/2 layout, read back from `slot-i/<digest>.q42` and checked
//! against the digest, the zero pad and both parity rows.

use super::{code, ensure, hex_digest, invalid};
use crate::bench_server::frame_inventory::Inventory;
use qoredb_goals::GoalError;
use sha2::{Digest, Sha256};
use std::os::unix::fs::MetadataExt;
use std::{fs, io::Read, path::Path};

/// Largest object the external tier accepts.
pub(super) const OBJECT_MAX: u64 = 9 * 1024 * 1024;

/// Length of one 4/2 row of the control object at `index`.
pub(super) fn length(inv: &Inventory, index: usize) -> Result<u64, GoalError> {
    let through = inv
        .objects
        .get(index)
        .map(|(_, through)| *through)
        .ok_or_else(|| invalid("missing control range"))?;
    let end = usize::try_from(through).map_err(|_| invalid("unbounded control range"))?;
    let length = inv
        .sizes
        .get(
            end.checked_sub(1)
                .ok_or_else(|| invalid("empty control range"))?,
        )
        .map(|(_, length)| *length)
        .ok_or_else(|| invalid("missing control range length"))?;
    ensure(
        (1..=OBJECT_MAX).contains(&length),
        "unbounded control object",
    )?;
    Ok(length)
}

/// Read one control object and return its exact bytes.
///
/// Every row must be a plain file with one link, be half the object, sit in
/// the group its role names, and reproduce the digest, the canonical pad and
/// the xor and weighted parity bytes.
pub(super) fn object(inv: &Inventory, root: &Path, index: usize) -> Result<Vec<u8>, GoalError> {
    let (name, _) = inv
        .objects
        .get(index)
        .ok_or_else(|| invalid("missing control range"))?;
    let digest = hex_digest(name)?;
    let length = length(inv, index)?;
    let slots = inv
        .code_slots
        .get(index)
        .ok_or_else(|| invalid("missing control slots"))?;
    let half = usize::try_from(code::piece(length, 2)).expect("bounded row");
    let mut rows = Vec::with_capacity(4);
    let mut used = Vec::with_capacity(4);
    for (role, &slot) in slots.iter().enumerate() {
        ensure(
            slot < 8 && slot / 2 == (usize::from(digest[0]) + role) % 4,
            "control row outside its coded group",
        )?;
        ensure(
            used.iter().all(|taken| *taken != slot),
            "aliased control row",
        )?;
        used.push(slot);
        let path = root
            .join(format!("slot-{slot}"))
            .join(format!("{}.q42", &name[..64]));
        let meta = path
            .symlink_metadata()
            .map_err(|_| GoalError::NotFound(format!("control row {}", path.display())))?;
        ensure(
            meta.is_file() && meta.nlink() == 1 && meta.len() == half as u64,
            "unsafe control row",
        )?;
        let mut bytes = Vec::with_capacity(half);
        fs::File::open(&path)?
            .take(half as u64 + 1)
            .read_to_end(&mut bytes)?;
        ensure(bytes.len() == half, "control row changed while reading")?;
        rows.push(bytes);
    }
    let mut raw = Vec::with_capacity(2 * half);
    for (even, odd) in rows[0].iter().zip(&rows[1]) {
        raw.push(*even);
        raw.push(*odd);
    }
    if length % 2 == 1 {
        ensure(raw.pop() == Some(0), "noncanonical control padding")?;
    }
    ensure(raw.len() as u64 == length, "control length mismatch")?;
    ensure(
        Sha256::digest(&raw).as_slice() == digest,
        "control digest mismatch",
    )?;
    for (i, (&x, &y)) in rows[0].iter().zip(&rows[1]).enumerate() {
        ensure(rows[2][i] == x ^ y, "control xor parity mismatch")?;
        ensure(
            rows[3][i] == x ^ code::xtime(y),
            "control weighted parity mismatch",
        )?;
    }
    Ok(raw)
}
