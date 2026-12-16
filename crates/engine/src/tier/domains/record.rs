//! Compact extent routes and complete slot commitments, not publication authority.
use super::layout::Route;
use super::*;

#[cfg(test)]
mod tests;
mod wire;
use wire::*;

const MAGIC: &[u8; 4] = b"QDR1";
const WITNESS_MAGIC: &[u8; 4] = b"QDW1";
const ROUTE_TAG: &[u8] = b"QoreDB/route/v1";
const WITNESS_TAG: &[u8] = b"QoreDB/witness/v1";
/// Magic plus the fixed header fields, before the per-range steps.
const HEADER: usize = 64;
/// One range's original length and group slot mask.
const STEP: usize = 5;
const HASH: usize = 32;
const MAX_COUNT: usize = 256;
pub(super) const MAX_ROUTE: usize = HEADER + STEP * MAX_COUNT + HASH;
pub(super) const MAX_WITNESS: usize = 40 + HASH * SLOTS;

#[derive(Clone, Copy)]
struct Span {
    len: usize,
    mask: u8,
}

/// A decoded unit route. `lengths` are the full slot file lengths.
pub(crate) struct Record {
    pub after: u64,
    pub through: u64,
    pub prior_ranges: u64,
    pub prior_bytes: u64,
    pub id: [u8; 32],
    pub lengths: [usize; SLOTS],
    pub count: usize,
    pub name: String,
    n: usize,
    active: u16,
    spans: Vec<Span>,
}

fn checksum(root: &[u8; 32], after: u64, body: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(ROUTE_TAG);
    hash.update(root);
    hash.update(after.to_be_bytes());
    hash.update(body);
    hash.finalize().into()
}

fn witness_tag(record: &Record, root: &[u8; 32], body: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(WITNESS_TAG);
    hash.update(root);
    hash.update(record.after.to_be_bytes());
    hash.update(record.checksum(root));
    hash.update(body);
    hash.finalize().into()
}

impl Record {
    fn checksum(&self, root: &[u8; 32]) -> [u8; 32] {
        let mut body = Vec::with_capacity(HEADER + STEP * self.count);
        body.extend_from_slice(MAGIC);
        body.extend_from_slice(&self.through.to_be_bytes());
        body.extend_from_slice(&self.prior_ranges.to_be_bytes());
        body.extend_from_slice(&self.prior_bytes.to_be_bytes());
        body.extend_from_slice(&self.id);
        body.extend_from_slice(&(self.count as u16).to_be_bytes());
        body.extend_from_slice(&self.active.to_be_bytes());
        for span in &self.spans {
            let len = u32::try_from(span.len).expect("domain range fits its wire field");
            body.extend_from_slice(&len.to_be_bytes());
            body.push(span.mask);
        }
        checksum(root, self.after, &body)
    }

    /// The position this locator names, refusing any field its route disagrees with.
    fn position(&self, loc: Locator) -> Result<usize> {
        let span = loc
            .extent
            .ok_or(Error::Corrupt("domain route without a catalog extent"))?;
        if span.id != self.id
            || span.after != self.after
            || span.count != self.count
            || span.index >= self.count
        {
            return Err(Error::Corrupt(
                "domain route extent differs from its record",
            ));
        }
        if self.spans[span.index].len != loc.len {
            return Err(Error::Corrupt(
                "domain route length differs from its record",
            ));
        }
        slots(loc, self.spans[span.index].mask, self.n)?;
        Ok(span.index)
    }

    fn advance(&self, span: Span, cursor: &mut [usize; SLOTS]) -> Result<()> {
        let step = piece(span.len, self.n)?;
        for group in 0..self.n {
            let slot = 2 * group + usize::from((span.mask >> group) & 1);
            cursor[slot] = add(cursor[slot], step)?;
        }
        Ok(())
    }

    fn route_at(&self, loc: Locator, cursor: &mut [usize; SLOTS]) -> Result<Route> {
        let index = self.position(loc)?;
        let span = self.spans[index];
        let assigned = slots(loc, span.mask, self.n)?;
        let step = piece(span.len, self.n)?;
        let mut offsets = [0; MAX_GROUPS];
        for role in 0..self.n {
            offsets[role] = cursor[assigned[role]];
            cursor[assigned[role]] = add(cursor[assigned[role]], step)?;
        }
        if self.n == 4 {
            let extent = loc.extent.expect("checked extent");
            if offsets[..4] != extent.offsets || assigned[..4] != loc.code_slots() {
                return Err(Error::Corrupt(
                    "domain route differs from its catalog half-spans",
                ));
            }
            for role in 0..4 {
                if self.lengths[assigned[role]] != extent.lengths[role] {
                    return Err(Error::Corrupt(
                        "domain route differs from its catalog half-spans",
                    ));
                }
            }
        }
        Ok(Route {
            loc,
            slots: assigned,
            offsets,
        })
    }

    fn unit(&self, routes: Vec<Route>) -> Unit {
        Unit {
            after: self.after,
            through: self.through,
            prior_ranges: self.prior_ranges,
            prior_bytes: self.prior_bytes,
            name: self.name.clone(),
            routes,
            lengths: self.lengths,
        }
    }

    /// One exact range with its wider slots and offsets, over full slot file lengths.
    pub(super) fn select(&self, loc: Locator) -> Result<Unit> {
        let index = self.position(loc)?;
        let mut cursor = [0; SLOTS];
        for span in &self.spans[..index] {
            self.advance(*span, &mut cursor)?;
        }
        let route = self.route_at(loc, &mut cursor)?;
        Ok(self.unit(vec![route]))
    }

    /// The complete layout of every supplied range, for ordered repair.
    pub(crate) fn bind(&self, locs: &[Locator]) -> Result<Unit> {
        if locs.len() != self.count {
            return Err(Error::Corrupt(
                "domain locator count differs from its route",
            ));
        }
        let mut cursor = [0; SLOTS];
        let mut routes = Vec::with_capacity(self.count);
        for (i, &loc) in locs.iter().enumerate() {
            if self.position(loc)? != i {
                return Err(Error::Corrupt(
                    "domain locator order differs from its route",
                ));
            }
            routes.push(self.route_at(loc, &mut cursor)?);
        }
        if cursor != self.lengths {
            return Err(Error::Corrupt(
                "domain layout differs from its file lengths",
            ));
        }
        Ok(self.unit(routes))
    }
}

/// The wire bytes of one trusted unit route, refusing any unit whose names,
/// counters, sizes, masks, offsets or catalog half-spans disagree.
pub(super) fn encode(unit: &Unit, n: usize, root: &[u8; 32]) -> Result<Vec<u8>> {
    width(n)?;
    let count = unit.routes.len();
    if !(1..=MAX_COUNT).contains(&count) {
        return Err(Error::Corrupt("invalid domain unit range count"));
    }
    if unit.through <= unit.after || unit.prior_bytes < unit.prior_ranges {
        return Err(Error::Corrupt("inconsistent domain unit counters"));
    }
    let mut cursor = [0; SLOTS];
    let mut total = 0usize;
    let mut spans = Vec::with_capacity(count);
    let mut id = None;
    for (i, route) in unit.routes.iter().enumerate() {
        let loc = route.loc;
        let extent = loc
            .extent
            .ok_or(Error::Corrupt("domain route without a catalog extent"))?;
        if extent.index != i || extent.count != count || extent.after != unit.after {
            return Err(Error::Corrupt(
                "domain extent position differs from its unit",
            ));
        }
        if *id.get_or_insert(extent.id) != extent.id {
            return Err(Error::Corrupt("domain unit mixes extent ids"));
        }
        total = add(total, loc.len)?;
        if count != 1 && total > EXTENT_BYTES {
            return Err(Error::Corrupt("domain unit exceeds its size bound"));
        }
        let step = piece(loc.len, n)?;
        let mask = mask_of(loc, &route.slots, n)?;
        slots(loc, mask, n)?;
        let mut offsets = [0; MAX_GROUPS];
        for role in 0..n {
            let slot = route.slots[role];
            offsets[role] = cursor[slot];
            cursor[slot] = add(cursor[slot], step)?;
        }
        if offsets != route.offsets {
            return Err(Error::Corrupt(
                "domain route offsets differ from their layout",
            ));
        }
        if n == 4
            && (offsets[..4] != extent.offsets
                || extent
                    .offsets
                    .into_iter()
                    .zip(extent.lengths)
                    .any(|(off, len)| off + step > len))
        {
            return Err(Error::Corrupt(
                "domain route differs from its catalog half-spans",
            ));
        }
        spans.push(Span { len: loc.len, mask });
    }
    let id = id.ok_or(Error::Corrupt("empty domain unit"))?;
    if unit.lengths != cursor {
        return Err(Error::Corrupt("domain unit lengths differ from its layout"));
    }
    if unit.name != name(&id, n) {
        return Err(Error::Corrupt("domain unit name differs from its extent"));
    }
    if n == 4 {
        for route in &unit.routes {
            let extent = route.loc.extent.expect("checked extent");
            for role in 0..4 {
                if cursor[route.slots[role]] != extent.lengths[role] {
                    return Err(Error::Corrupt(
                        "domain file lengths differ from their catalog extent",
                    ));
                }
            }
        }
    }
    let active = cursor
        .iter()
        .enumerate()
        .fold(0u16, |m, (slot, len)| m | (u16::from(*len > 0) << slot));
    let mut raw = Vec::with_capacity(HEADER + STEP * count + HASH);
    raw.extend_from_slice(MAGIC);
    raw.extend_from_slice(&unit.through.to_be_bytes());
    raw.extend_from_slice(&unit.prior_ranges.to_be_bytes());
    raw.extend_from_slice(&unit.prior_bytes.to_be_bytes());
    raw.extend_from_slice(&id);
    raw.extend_from_slice(&(count as u16).to_be_bytes());
    raw.extend_from_slice(&active.to_be_bytes());
    for span in &spans {
        let len =
            u32::try_from(span.len).map_err(|_| Error::Corrupt("domain range exceeds u32"))?;
        raw.extend_from_slice(&len.to_be_bytes());
        raw.push(span.mask);
    }
    let tag = checksum(root, unit.after, &raw);
    raw.extend_from_slice(&tag);
    Ok(raw)
}

/// Authenticate one record against the root and base key. A width that the
/// masks, active slots or derived layout do not support is refused.
pub(super) fn decode(raw: &[u8], after: u64, n: usize, root: &[u8; 32]) -> Result<Record> {
    width(n)?;
    if raw.len() < HEADER + STEP + HASH || &raw[..4] != MAGIC {
        return Err(Error::Corrupt("invalid domain route header"));
    }
    let count = u16::from_be_bytes(raw[60..62].try_into().expect("range count")) as usize;
    if !(1..=MAX_COUNT).contains(&count) {
        return Err(Error::Corrupt("invalid domain route range count"));
    }
    let body = HEADER + STEP * count;
    if raw.len() != body + HASH {
        return Err(Error::Corrupt("invalid domain route length"));
    }
    if checksum(root, after, &raw[..body]).as_slice() != &raw[body..] {
        return Err(Error::Corrupt("domain route checksum mismatch"));
    }
    let through = u64::from_be_bytes(raw[4..12].try_into().expect("through"));
    let prior_ranges = u64::from_be_bytes(raw[12..20].try_into().expect("prior ranges"));
    let prior_bytes = u64::from_be_bytes(raw[20..28].try_into().expect("prior bytes"));
    if through <= after || prior_bytes < prior_ranges {
        return Err(Error::Corrupt("inconsistent domain route counters"));
    }
    let id: [u8; 32] = raw[28..60].try_into().expect("extent id");
    let active = u16::from_be_bytes(raw[62..64].try_into().expect("active slots"));
    let mut cursor = [0; SLOTS];
    let mut total = 0usize;
    let mut spans = Vec::with_capacity(count);
    for bytes in raw[HEADER..body].as_chunks::<STEP>().0 {
        let len = u32::from_be_bytes(bytes[..4].try_into().expect("range length")) as usize;
        let mask = bytes[4];
        total = add(total, len)?;
        if count != 1 && total > EXTENT_BYTES {
            return Err(Error::Corrupt("domain record exceeds its size bound"));
        }
        let step = piece(len, n)?;
        if mask & !((1u8 << n) - 1) != 0 {
            return Err(Error::Corrupt("domain slot mask exceeds its width"));
        }
        for group in 0..n {
            let slot = 2 * group + usize::from((mask >> group) & 1);
            if active & (1 << slot) == 0 {
                return Err(Error::Corrupt("domain route names an inactive slot"));
            }
            cursor[slot] = add(cursor[slot], step)?;
        }
        spans.push(Span { len, mask });
    }
    let lengths = cursor;
    let derived = lengths
        .iter()
        .enumerate()
        .fold(0u16, |m, (slot, len)| m | (u16::from(*len > 0) << slot));
    if active != derived {
        return Err(Error::Corrupt("domain active mask differs from its layout"));
    }
    Ok(Record {
        after,
        through,
        prior_ranges,
        prior_bytes,
        id,
        lengths,
        count,
        name: name(&id, n),
        n,
        active,
        spans,
    })
}

/// The four-group layout straight from the catalog's own half-spans, for reads.
pub(super) fn direct(loc: Locator) -> Result<Unit> {
    let extent = loc
        .extent
        .ok_or(Error::Corrupt("coded read without a catalog extent"))?;
    let step = piece(loc.len, 4)?;
    let code = loc.code_slots();
    let mut slots = [0; MAX_GROUPS];
    slots[..4].copy_from_slice(&code);
    let mut offsets = [0; MAX_GROUPS];
    let mut lengths = [0; SLOTS];
    for (role, slot) in code.into_iter().enumerate() {
        if extent.lengths[role] < extent.offsets[role] + step {
            return Err(Error::Corrupt("direct span exceeds its catalog file"));
        }
        offsets[role] = extent.offsets[role];
        lengths[slot] = extent.lengths[role];
    }
    Ok(Unit {
        after: extent.after,
        through: extent.after,
        prior_ranges: 0,
        prior_bytes: 0,
        name: name(&extent.id, 4),
        routes: vec![Route {
            loc,
            slots,
            offsets,
        }],
        lengths,
    })
}

/// The per-slot commitments of one record, bound to the root, the base key and
/// that record's own checksum. Only slots with a stored file may be named.
pub(super) fn witnesses(
    record: &Record,
    hashes: &[Option<[u8; 32]>; SLOTS],
    root: &[u8; 32],
) -> Result<Vec<u8>> {
    let mut mask = 0u16;
    for (slot, hash) in hashes.iter().enumerate() {
        if hash.is_none() {
            continue;
        }
        if record.active & (1 << slot) == 0 {
            return Err(Error::Corrupt("domain witness names an inactive slot"));
        }
        mask |= 1 << slot;
    }
    let occupied = mask.count_ones() as usize;
    if occupied == 0 || mask != record.active {
        return Err(Error::Corrupt("incomplete domain witness"));
    }
    let mut raw = Vec::with_capacity(40 + HASH * occupied);
    raw.extend_from_slice(WITNESS_MAGIC);
    raw.extend_from_slice(&mask.to_be_bytes());
    raw.extend_from_slice(&[0, 0]);
    for hash in hashes.iter().flatten() {
        raw.extend_from_slice(hash);
    }
    let tag = witness_tag(record, root, &raw);
    raw.extend_from_slice(&tag);
    Ok(raw)
}

/// Authenticate a witness against this record, refusing absent slots, stray
/// bits, non-zero reservations, a wrong width and a different record generation.
pub(super) fn parse_witnesses(
    raw: &[u8],
    record: &Record,
    root: &[u8; 32],
) -> Result<[Option<[u8; 32]>; SLOTS]> {
    if raw.len() < 40 || &raw[..4] != WITNESS_MAGIC {
        return Err(Error::Corrupt("invalid domain witness"));
    }
    let mask = u16::from_be_bytes(raw[4..6].try_into().expect("witness mask"));
    if raw[6] != 0 || raw[7] != 0 {
        return Err(Error::Corrupt("invalid domain witness reservation"));
    }
    if mask != record.active {
        return Err(Error::Corrupt("domain witness differs from active slots"));
    }
    let occupied = mask.count_ones() as usize;
    if occupied == 0 || raw.len() != 40 + HASH * occupied {
        return Err(Error::Corrupt("invalid domain witness length"));
    }
    let body = 8 + HASH * occupied;
    if witness_tag(record, root, &raw[..body]).as_slice() != &raw[body..] {
        return Err(Error::Corrupt("domain witness checksum mismatch"));
    }
    let mut out = [None; SLOTS];
    let mut at = 8;
    for (slot, cell) in out.iter_mut().enumerate() {
        if mask & (1 << slot) == 0 {
            continue;
        }
        *cell = Some(raw[at..at + HASH].try_into().expect("witness hash"));
        at += HASH;
    }
    Ok(out)
}
