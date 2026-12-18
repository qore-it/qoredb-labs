//! Independently build expected sector, route and root bytes for D051.
use crate::order_check::{Result, bad, require};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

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

fn hex32(value: &str) -> Result<[u8; 32]> {
    require(
        value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "invalid sector commitment",
    )?;
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[i * 2..i * 2 + 2], 16)
            .map_err(|_| bad("invalid sector commitment"))?;
    }
    Ok(out)
}

fn number(value: &Value, key: &str) -> Result<u64> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("expected sector integer"))
}

fn byte(value: &Value, key: &str) -> Result<u8> {
    let raw = number(value, key)?;
    require(raw <= u8::MAX as u64, "sector byte out of range")?;
    Ok(raw as u8)
}

fn raw_byte(value: &Value) -> Result<u8> {
    let raw = value.as_u64().ok_or_else(|| bad("expected sector byte"))?;
    require(raw <= u8::MAX as u64, "sector byte out of range")?;
    Ok(raw as u8)
}

fn array<'a>(value: &'a Value, key: &str) -> Result<&'a [Value]> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| items.as_slice())
        .ok_or_else(|| bad("missing sector array"))
}

fn domain_of(cut: &Value) -> Result<[u8; 16]> {
    let raw = cut
        .get("domain")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing sector domain"))?;
    require(raw.len() == 16, "invalid sector domain")?;
    let mut out = [0u8; 16];
    for (slot, item) in out.iter_mut().zip(raw) {
        *slot = raw_byte(item)?;
    }
    Ok(out)
}

fn base_cut(input: &Value, domain: [u8; 16]) -> Result<(u64, [u8; 32])> {
    require(number(input, "actor")? == 0, "sector actor must be zero")?;
    let base = input
        .get("base")
        .ok_or_else(|| bad("missing sector base"))?;
    require(number(base, "branch")? == 0, "sector branch must be zero")?;
    require(number(base, "policy")? == 0, "sector policy must be zero")?;
    let cut = base.get("cut").ok_or_else(|| bad("missing sector cut"))?;
    require(number(cut, "epoch")? == 1, "sector cut epoch must be one")?;
    require(domain_of(cut)? == domain, "sector cut domain differs")?;
    let through = number(cut, "through")?;
    let commitment = cut
        .get("commitment")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("missing sector commitment"))?;
    Ok((through, hex32(commitment)?))
}

enum Choice {
    Latest,
    Effective(i64),
}

fn choice(value: &Value) -> Result<Choice> {
    if value.as_str() == Some("Latest") {
        return Ok(Choice::Latest);
    }
    if let Some(fields) = value.as_object()
        && fields.len() == 1
        && let Some(at) = fields.get("Effective").and_then(Value::as_i64)
    {
        return Ok(Choice::Effective(at));
    }
    Err(bad("unknown sector select"))
}

fn seen(read: &Value) -> Result<Option<((u64, u16), i64)>> {
    let value = match read.get("seen") {
        None => return Ok(None),
        Some(value) if value.is_null() => return Ok(None),
        Some(value) => value,
    };
    let parts = value.as_array().ok_or_else(|| bad("invalid sector seen"))?;
    require(parts.len() == 2, "invalid sector seen")?;
    let version = parts[0]
        .as_object()
        .ok_or_else(|| bad("invalid sector version"))?;
    require(version.len() == 2, "invalid sector version")?;
    let transaction = version
        .get("transaction")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("invalid sector version"))?;
    let ordinal = version
        .get("ordinal")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("invalid sector version"))?;
    require(ordinal <= u16::MAX as u64, "sector ordinal out of range")?;
    let time = parts[1]
        .as_i64()
        .ok_or_else(|| bad("invalid sector seen time"))?;
    Ok(Some(((transaction, ordinal as u16), time)))
}

fn verdict_code(decision: &Value) -> Result<u8> {
    match decision
        .get("verdict")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("missing sector verdict"))?
    {
        "Committed" => Ok(1),
        "ReadOnly" => Ok(2),
        "Conflict" => Ok(3),
        "Exists" => Ok(4),
        _ => Err(bad("unknown sector verdict")),
    }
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
}

impl Encoder {
    fn new(rows: usize) -> Self {
        Self {
            meta: Vec::new(),
            values: Vec::new(),
            prior: BTreeMap::new(),
            routes: BTreeMap::new(),
            bitmap: [0u8; 32],
            nibbles: Vec::with_capacity(rows),
            writes: 0,
        }
    }

    fn row(&mut self, index: usize, input: &Value, decision: &Value) -> Result<()> {
        let slot = u16::try_from(index + 1).map_err(|_| bad("sector slot overflow"))?;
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

pub(super) fn build(
    domain: [u8; 16],
    k: usize,
    epoch: u64,
    rows: &[(Value, Value)],
) -> Result<Expected> {
    require(k == 2 || k == 3, "invalid sector width")?;
    require(
        rows.len() == 512 || rows.len() == 1536,
        "invalid sector row count",
    )?;
    let mut encoder = Encoder::new(rows.len());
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

    let rows_digest = digest(&serde_json::to_vec(rows)?);
    let mut header = Vec::with_capacity(73);
    header.extend_from_slice(b"QDBSEC01");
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

#[cfg(test)]
mod tests;
