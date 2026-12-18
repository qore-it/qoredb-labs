//! Independently build expected sector, route and root bytes for D051.
use crate::order_check::{Result, bad, require};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

mod input;
use input::{Choice, array, base_cut, byte, choice, number, raw_byte, seen, verdict_code};

const PAGE: usize = 4096;
const SECTOR: usize = 512;
const BODY: usize = 480;
const TEXT: usize = 472;

pub(super) struct Expected {
    pub root: Vec<u8>,
    pub packs: Vec<Vec<u8>>,
    pub routes: Vec<u8>,
    pub meta: usize,
    pub writes: usize,
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn test_key(domain: [u8; 16]) -> [u8; 32] {
    let mut raw = b"qoredb/sector-test/v1".to_vec();
    raw.extend_from_slice(&domain);
    digest(&raw)
}

struct ValueRecord {
    slot: u16,
    ordinal: u8,
    body: [u8; BODY],
}

struct Encoder {
    meta: Vec<u8>,
    values: Vec<ValueRecord>,
    prior: BTreeMap<u8, (u16, u8)>,
    routes: BTreeMap<u8, Vec<(u16, u8, i32)>>,
    bitmap: [u8; 32],
    nibbles: Vec<u8>,
    writes: usize,
    first_position: usize,
}

impl Encoder {
    fn new(rows: usize, first_position: usize, prior: BTreeMap<u8, (u16, u8)>) -> Self {
        Self {
            meta: Vec::new(),
            values: Vec::new(),
            prior,
            routes: BTreeMap::new(),
            bitmap: [0u8; 32],
            nibbles: Vec::with_capacity(rows),
            writes: 0,
            first_position,
        }
    }

    fn row(&mut self, index: usize, input: &Value, decision: &Value) -> Result<()> {
        let slot = self
            .first_position
            .checked_add(index)
            .and_then(|position| position.checked_add(1))
            .and_then(|slot| u16::try_from(slot).ok())
            .ok_or_else(|| bad("sector slot overflow"))?;
        let id = number(input, "id")?;
        let verdict = verdict_code(decision)?;
        let reads = array(input, "reads")?;
        let spans = array(input, "spans")?;
        let unique = array(input, "unique")?;
        let writes = array(input, "writes")?;
        require(
            (verdict != 1 || !writes.is_empty()) && (verdict != 2 || writes.is_empty()),
            "invalid sector write count for verdict",
        )?;
        require(
            [reads.len(), spans.len(), unique.len(), writes.len()]
                .iter()
                .all(|&count| count <= u8::MAX as usize),
            "sector metadata count exceeds byte",
        )?;
        require(writes.len() <= 4, "sector row write count exceeds profile")?;

        self.meta.extend_from_slice(&id.to_le_bytes());
        self.meta.push(verdict);
        self.meta.extend([
            reads.len() as u8,
            spans.len() as u8,
            unique.len() as u8,
            writes.len() as u8,
        ]);
        for read in reads {
            self.meta.push(byte(read, "key")?);
            let select = read
                .get("select")
                .ok_or_else(|| bad("missing sector select"))?;
            match choice(select)? {
                Choice::Latest => self.meta.push(0),
                Choice::Effective(at) => {
                    self.meta.push(1);
                    self.meta.extend_from_slice(&at.to_le_bytes());
                }
            }
            match seen(read)? {
                None => self.meta.push(0),
                Some(((transaction, ordinal), time)) => {
                    self.meta.push(1);
                    self.meta.extend_from_slice(&transaction.to_le_bytes());
                    self.meta.extend_from_slice(&ordinal.to_le_bytes());
                    self.meta.extend_from_slice(&time.to_le_bytes());
                }
            }
        }
        for span in spans {
            let pair = span.as_array().ok_or_else(|| bad("invalid sector span"))?;
            require(pair.len() == 2, "invalid sector span")?;
            self.meta.push(raw_byte(&pair[0])?);
            self.meta.push(raw_byte(&pair[1])?);
        }
        for key in unique {
            self.meta.push(raw_byte(key)?);
        }

        let committed = verdict == 1;
        for (write_index, write) in writes.iter().enumerate() {
            let ordinal =
                u8::try_from(write_index).map_err(|_| bad("sector ordinal out of range"))?;
            let key = byte(write, "key")?;
            let time = i32::try_from(
                write
                    .get("time")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| bad("invalid sector write time"))?,
            )
            .map_err(|_| bad("sector write time out of range"))?;
            let previous = if committed {
                self.prior.insert(key, (slot, ordinal))
            } else {
                None
            };
            let (prev_slot, prev_ordinal) = previous.unwrap_or((0, 0));
            let put = write
                .get("edit")
                .and_then(Value::as_object)
                .filter(|fields| fields.len() == 1)
                .and_then(|fields| fields.get("Put"))
                .and_then(Value::as_str)
                .ok_or_else(|| bad("sector write edit must be Put"))?;
            require(put.len() == TEXT, "sector write text must be 472 bytes")?;
            let mut body = [0u8; BODY];
            body[..TEXT].copy_from_slice(put.as_bytes());
            body[TEXT] = key;
            body[TEXT + 1..TEXT + 5].copy_from_slice(&time.to_le_bytes());
            body[TEXT + 5..TEXT + 7].copy_from_slice(&prev_slot.to_le_bytes());
            body[TEXT + 7] = prev_ordinal;
            self.values.push(ValueRecord {
                slot,
                ordinal,
                body,
            });
            if committed {
                self.routes
                    .entry(key)
                    .or_default()
                    .push((slot, ordinal, time));
                self.bitmap[(key / 8) as usize] |= 1u8 << (key % 8);
            }
            self.writes += 1;
        }
        let nibble = (writes.len() as u8) | if committed { 8 } else { 0 };
        self.nibbles.push(nibble);
        Ok(())
    }
}

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut out = 0u8;
    while b != 0 {
        if b & 1 != 0 {
            out ^= a;
        }
        let high = a & 0x80;
        a <<= 1;
        if high != 0 {
            a ^= 0x1d;
        }
        b >>= 1;
    }
    out
}

fn packed_roles(image: &[u8], k: usize) -> Vec<Vec<u8>> {
    let stripes = image.len() / (k * PAGE);
    let length = stripes * PAGE;
    let mut roles = vec![vec![0u8; length]; k + 2];
    let mut coefficients = Vec::with_capacity(k);
    let mut coefficient = 1u8;
    for _ in 0..k {
        coefficients.push(coefficient);
        coefficient = gf_mul(coefficient, 2);
    }
    let tables: Vec<[u8; 256]> = coefficients
        .iter()
        .map(|&coefficient| {
            let mut table = [0u8; 256];
            for (value, slot) in table.iter_mut().enumerate() {
                *slot = gf_mul(coefficient, value as u8);
            }
            table
        })
        .collect();
    for stripe in 0..stripes {
        let base = stripe * PAGE;
        for lane in 0..k {
            let index = stripe * k + lane;
            let page = &image[index * PAGE..(index + 1) * PAGE];
            roles[lane][base..base + PAGE].copy_from_slice(page);
            for (offset, &value) in page.iter().enumerate() {
                roles[k][base + offset] ^= value;
                roles[k + 1][base + offset] ^= tables[lane][value as usize];
            }
        }
    }
    roles
}

fn pack_nibbles(nibbles: &[u8]) -> Result<Vec<u8>> {
    require(nibbles.len().is_multiple_of(2), "odd sector row count")?;
    let mut out = Vec::with_capacity(nibbles.len() / 2);
    for pair in nibbles.as_chunks::<2>().0 {
        out.push((pair[0] & 0x0f) | (pair[1] << 4));
    }
    Ok(out)
}

fn segment(
    domain: [u8; 16],
    k: usize,
    epoch: u64,
    rows: &[(Value, Value)],
    first_position: usize,
    magic: &[u8; 8],
    prior: &mut BTreeMap<u8, (u16, u8)>,
) -> Result<Expected> {
    require(k == 2 || k == 3, "invalid sector width")?;
    require(
        rows.len() == 512 || rows.len() == 1536,
        "invalid sector row count",
    )?;
    require(
        first_position
            .checked_add(rows.len())
            .is_some_and(|end| end <= u16::MAX as usize),
        "sector slot overflow",
    )?;
    let carried = std::mem::take(prior);
    let mut encoder = Encoder::new(rows.len(), first_position, carried);
    for (group_index, group) in rows.chunks(8).enumerate() {
        let (first_input, _) = group.first().ok_or_else(|| bad("empty sector group"))?;
        let shared = base_cut(first_input, domain)?;
        for (input, _) in &group[1..] {
            require(
                base_cut(input, domain)? == shared,
                "mixed sector group base",
            )?;
        }
        encoder.meta.extend_from_slice(&shared.0.to_le_bytes());
        encoder.meta.extend_from_slice(&shared.1);
        for (offset, (input, decision)) in group.iter().enumerate() {
            encoder.row(group_index * 8 + offset, input, decision)?;
        }
    }
    require(
        encoder.writes == encoder.values.len(),
        "sector write count diverged",
    )?;
    require(
        encoder.writes <= u16::MAX as usize,
        "sector write count exceeds u16",
    )?;
    require(
        rows.len() <= u16::MAX as usize,
        "sector row count exceeds u16",
    )?;
    require(
        encoder.meta.len() <= u32::MAX as usize,
        "sector metadata exceeds u32",
    )?;
    *prior = std::mem::take(&mut encoder.prior);

    let rows_digest = digest(&serde_json::to_vec(rows)?);
    let mut header = Vec::with_capacity(73);
    header.extend_from_slice(magic);
    header.extend_from_slice(&epoch.to_le_bytes());
    header.extend_from_slice(&domain);
    header.push(k as u8);
    header.extend_from_slice(&(rows.len() as u16).to_le_bytes());
    header.extend_from_slice(&(encoder.writes as u16).to_le_bytes());
    header.extend_from_slice(&(encoder.meta.len() as u32).to_le_bytes());
    header.extend_from_slice(&rows_digest);
    require(header.len() == 73, "sector header length changed")?;

    let key = test_key(domain);
    let mut image =
        Vec::with_capacity(encoder.values.len() * SECTOR + encoder.meta.len() + k * PAGE);
    for record in &encoder.values {
        let mut mac =
            Hmac::<Sha256>::new_from_slice(&key).map_err(|_| bad("invalid sector key"))?;
        mac.update(&header);
        mac.update(b"v");
        mac.update(&record.slot.to_le_bytes());
        mac.update(&[record.ordinal]);
        mac.update(&record.body);
        let tag = mac.finalize();
        let bytes = tag.into_bytes();
        image.extend_from_slice(&record.body);
        image.extend_from_slice(bytes.as_slice());
    }
    image.extend_from_slice(&encoder.meta);
    let unit = k * PAGE;
    let padded = image.len().next_multiple_of(unit);
    image.resize(padded, 0);
    let packs = packed_roles(&image, k);

    let mut routes = Vec::new();
    for (&key_id, entries) in &encoder.routes {
        require(entries.len() <= 64, "sector route exceeds 64 entries")?;
        let mut body = [0u8; BODY];
        body[0] = entries.len() as u8;
        let mut at = 1usize;
        for &(slot, ordinal, time) in entries {
            body[at..at + 2].copy_from_slice(&slot.to_le_bytes());
            body[at + 2] = ordinal;
            body[at + 3..at + 7].copy_from_slice(&time.to_le_bytes());
            at += 7;
        }
        require(at <= BODY, "sector route overflow")?;
        let mut mac =
            Hmac::<Sha256>::new_from_slice(&key).map_err(|_| bad("invalid sector key"))?;
        mac.update(&header);
        mac.update(b"r");
        mac.update(&[key_id]);
        mac.update(&body);
        let tag = mac.finalize();
        let bytes = tag.into_bytes();
        routes.extend_from_slice(&body);
        routes.extend_from_slice(bytes.as_slice());
    }
    routes.resize(routes.len().next_multiple_of(PAGE), 0);

    let mut root =
        Vec::with_capacity(header.len() + 32 + encoder.nibbles.len() / 2 + (packs.len() + 1) * 32);
    root.extend_from_slice(&header);
    root.extend_from_slice(&encoder.bitmap);
    root.extend_from_slice(&pack_nibbles(&encoder.nibbles)?);
    for pack in &packs {
        root.extend_from_slice(&digest(pack));
    }
    root.extend_from_slice(&digest(&routes));
    Ok(Expected {
        root,
        packs,
        routes,
        meta: encoder.meta.len(),
        writes: encoder.writes,
    })
}

pub(super) fn build(
    domain: [u8; 16],
    k: usize,
    epoch: u64,
    rows: &[(Value, Value)],
) -> Result<Expected> {
    let mut prior = BTreeMap::new();
    segment(domain, k, epoch, rows, 0, b"QDBSEC01", &mut prior)
}

pub(super) fn sequence(
    domain: [u8; 16],
    k: usize,
    epoch: u64,
    rows: &[(Value, Value)],
) -> Result<Vec<Expected>> {
    const GENERATION: usize = 1536;
    require(
        !rows.is_empty() && rows.len().is_multiple_of(GENERATION) && rows.len() / GENERATION <= 8,
        "invalid sequence row count",
    )?;
    let generations = rows.len() / GENERATION;
    let mut prior = BTreeMap::new();
    let mut out = Vec::with_capacity(generations);
    for index in 0..generations {
        let first_position = index
            .checked_mul(GENERATION)
            .ok_or_else(|| bad("sector slot overflow"))?;
        let end = first_position
            .checked_add(GENERATION)
            .ok_or_else(|| bad("sector slot overflow"))?;
        let segment_rows = rows
            .get(first_position..end)
            .ok_or_else(|| bad("invalid sequence row count"))?;
        out.push(segment(
            domain,
            k,
            epoch,
            segment_rows,
            first_position,
            b"QDBSEQ01",
            &mut prior,
        )?);
    }
    Ok(out)
}

#[cfg(test)]
mod sequence_tests;
#[cfg(test)]
mod tests;
