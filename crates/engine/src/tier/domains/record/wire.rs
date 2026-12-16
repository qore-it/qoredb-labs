//! Layout primitives shared by a unit route, its record and its witnesses.
use super::*;
use std::fmt::Write as _;

pub(super) fn width(n: usize) -> Result<()> {
    (4..=6)
        .contains(&n)
        .then_some(())
        .ok_or(Error::Invalid("domain code width must be 4, 5 or 6"))
}

pub(super) fn piece(len: usize, n: usize) -> Result<usize> {
    width(n)?;
    let piece = len.div_ceil(n - 2);
    if len == 0 || piece > EXTENT_BYTES {
        return Err(Error::Corrupt("domain range exceeds its file bound"));
    }
    Ok(piece)
}

pub(super) fn add(at: usize, step: usize) -> Result<usize> {
    at.checked_add(step)
        .ok_or(Error::Corrupt("domain layout overflow"))
}

pub(super) fn name(id: &[u8; 32], n: usize) -> String {
    let mut name = String::with_capacity(68);
    for b in id {
        write!(name, "{b:02x}").expect("string");
    }
    name.push_str(match n {
        4 => ".qex",
        5 => ".qd5",
        _ => ".qd6",
    });
    name
}

/// The four catalog slot halves, indexed by group rather than by role.
fn base(loc: Locator) -> [u8; 4] {
    let mut bits = [0u8; 4];
    for (role, slot) in loc.code_slots().into_iter().enumerate() {
        bits[(usize::from(loc.digest[0]) + role) % 4] = (slot & 1) as u8;
    }
    bits
}

/// The wider slots implied by a range's authenticated mask and role rotation.
pub(super) fn slots(loc: Locator, mask: u8, n: usize) -> Result<[usize; MAX_GROUPS]> {
    width(n)?;
    if mask & !((1u8 << n) - 1) != 0 {
        return Err(Error::Corrupt("domain slot mask exceeds its width"));
    }
    let bits = base(loc);
    for (group, bit) in bits.into_iter().enumerate() {
        if (mask >> group) & 1 != bit {
            return Err(Error::Corrupt(
                "domain slot mask differs from its catalog route",
            ));
        }
    }
    let d = usize::from(loc.digest[0]);
    Ok(std::array::from_fn(|role| {
        if role >= n {
            return 0;
        }
        let group = (d + role) % n;
        2 * group + usize::from((mask >> group) & 1)
    }))
}

/// The mask a trusted unit route commits to, refusing roles that left their group.
pub(super) fn mask_of(loc: Locator, slots: &[usize; MAX_GROUPS], n: usize) -> Result<u8> {
    width(n)?;
    let d = usize::from(loc.digest[0]);
    let mut mask = 0u8;
    for (role, &slot) in slots.iter().enumerate().take(n) {
        if slot / 2 != (d + role) % n {
            return Err(Error::Corrupt("domain route role differs from its group"));
        }
        mask |= ((slot & 1) as u8) << ((d + role) % n);
    }
    Ok(mask)
}
