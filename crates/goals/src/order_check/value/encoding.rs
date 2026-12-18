//! Independently build the expected D050 protected value-generation bytes.
use crate::order_check::{Result, bad, require};
use qoredb_goals::order::value::Layout;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const PAGE: usize = 4096;
const VALUE: usize = 472;
const PER_PAGE: usize = 8;
const TAIL: usize = PAGE - VALUE * PER_PAGE;

pub(super) struct Expected {
    pub root: Vec<u8>,
    pub packs: Vec<Vec<u8>>,
    pub committed: Vec<(u64, usize, usize)>,
    pub metadata: usize,
    pub writes: usize,
    pub bytes: usize,
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn hex32(value: &str) -> Result<[u8; 32]> {
    require(
        value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "invalid value commitment",
    )?;
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[i * 2..i * 2 + 2], 16)
            .map_err(|_| bad("invalid value commitment"))?;
    }
    Ok(out)
}

fn number(value: &Value, key: &str) -> Result<u64> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("expected value integer"))
}

fn byte(value: &Value, key: &str) -> Result<u8> {
    let raw = number(value, key)?;
    require(raw <= u8::MAX as u64, "value byte out of range")?;
    Ok(raw as u8)
}

fn raw_byte(value: &Value) -> Result<u8> {
    let raw = value.as_u64().ok_or_else(|| bad("expected value byte"))?;
    require(raw <= u8::MAX as u64, "value byte out of range")?;
    Ok(raw as u8)
}

fn domain_of(cut: &Value) -> Result<[u8; 16]> {
    let raw = cut
        .get("domain")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing value domain"))?;
    require(raw.len() == 16, "invalid value domain")?;
    let mut out = [0u8; 16];
    for (slot, item) in out.iter_mut().zip(raw) {
        *slot = raw_byte(item)?;
    }
    Ok(out)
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
    Err(bad("unknown value select"))
}

fn seen(read: &Value) -> Result<Option<((u64, u16), i64)>> {
    let value = match read.get("seen") {
        None => return Ok(None),
        Some(value) if value.is_null() => return Ok(None),
        Some(value) => value,
    };
    let parts = value.as_array().ok_or_else(|| bad("invalid value seen"))?;
    require(parts.len() == 2, "invalid value seen")?;
    let version = parts[0]
        .as_object()
        .ok_or_else(|| bad("invalid value version"))?;
    require(version.len() == 2, "invalid value version")?;
    let transaction = version
        .get("transaction")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("invalid value version"))?;
    let ordinal = version
        .get("ordinal")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("invalid value version"))?;
    require(ordinal <= u16::MAX as u64, "value ordinal out of range")?;
    let time = parts[1]
        .as_i64()
        .ok_or_else(|| bad("invalid value seen time"))?;
    Ok(Some(((transaction, ordinal as u16), time)))
}

fn start(layout: Layout, index: usize) -> usize {
    match layout {
        Layout::Dense => index * VALUE,
        Layout::Aligned | Layout::Slack => (index / PER_PAGE) * PAGE + (index % PER_PAGE) * VALUE,
    }
}

fn join(layout: Layout, values: &[u8], metadata: &[u8]) -> Vec<u8> {
    let writes = values.len() / VALUE;
    let pages = match layout {
        Layout::Dense => values.len().div_ceil(PAGE),
        Layout::Aligned | Layout::Slack => writes.div_ceil(PER_PAGE),
    };
    let mut image = vec![0u8; pages * PAGE];
    for (index, raw) in values.as_chunks::<VALUE>().0.iter().enumerate() {
        let at = start(layout, index);
        image[at..at + VALUE].copy_from_slice(raw);
    }
    if layout == Layout::Slack {
        let mut used = 0usize;
        for page in image.as_chunks_mut::<PAGE>().0 {
            let piece = (metadata.len() - used).min(TAIL);
            page[PAGE - TAIL..PAGE - TAIL + piece].copy_from_slice(&metadata[used..used + piece]);
            used += piece;
        }
        image.extend_from_slice(&metadata[used..]);
    } else {
        image.extend_from_slice(metadata);
    }
    image.resize(image.len().next_multiple_of(PAGE), 0);
    image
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
    if k == 1 {
        return vec![image.to_vec(); 3];
    }
    let pages = image.len() / PAGE;
    let stripes = pages.div_ceil(k);
    let mut roles = vec![vec![0u8; stripes * PAGE]; k + 2];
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
            if index >= pages {
                continue;
            }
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

pub(super) fn encode(
    domain: [u8; 16],
    epoch: u64,
    layout: Layout,
    k: usize,
    first: usize,
    rows: &[(Value, Value)],
    prior: &mut BTreeMap<u8, (u64, u16)>,
) -> Result<Expected> {
    require((1..=4).contains(&k), "invalid value width")?;
    let mut metadata = Vec::new();
    let mut values = Vec::new();
    let mut committed = Vec::new();
    let mut state = prior.clone();
    let mut total_writes = 0usize;
    for (index, (input, decision)) in rows.iter().enumerate() {
        let slot = (first as u64)
            .checked_add(index as u64)
            .and_then(|value| value.checked_add(1))
            .ok_or_else(|| bad("value slot overflow"))?;
        require(number(input, "actor")? == 0, "input actor must be zero")?;
        let base = input.get("base").ok_or_else(|| bad("missing value base"))?;
        require(number(base, "branch")? == 0, "input branch must be zero")?;
        require(number(base, "policy")? == 0, "input policy must be zero")?;
        let cut = base.get("cut").ok_or_else(|| bad("missing value cut"))?;
        let through = number(cut, "through")?;
        require(number(cut, "epoch")? == 1, "input epoch must be one")?;
        require(domain_of(cut)? == domain, "input domain differs")?;
        let commitment = cut
            .get("commitment")
            .and_then(Value::as_str)
            .ok_or_else(|| bad("missing value commitment"))?;
        let commitment = hex32(commitment)?;
        let verdict = match decision
            .get("verdict")
            .and_then(Value::as_str)
            .ok_or_else(|| bad("missing value verdict"))?
        {
            "Committed" => 1u8,
            "ReadOnly" => 2,
            "Conflict" => 3,
            "Exists" => 4,
            _ => return Err(bad("unknown value verdict")),
        };
        let reads = input
            .get("reads")
            .and_then(Value::as_array)
            .ok_or_else(|| bad("missing value reads"))?;
        let spans = input
            .get("spans")
            .and_then(Value::as_array)
            .ok_or_else(|| bad("missing value spans"))?;
        let unique = input
            .get("unique")
            .and_then(Value::as_array)
            .ok_or_else(|| bad("missing value unique"))?;
        let writes = input
            .get("writes")
            .and_then(Value::as_array)
            .ok_or_else(|| bad("missing value writes"))?;
        require(
            (verdict != 1 || !writes.is_empty()) && (verdict != 2 || writes.is_empty()),
            "invalid write count for verdict",
        )?;
        require(
            [reads.len(), spans.len(), unique.len(), writes.len()]
                .iter()
                .all(|&count| count <= u8::MAX as usize),
            "value metadata count exceeds byte",
        )?;
        metadata.extend(number(input, "id")?.to_le_bytes());
        metadata.extend(through.to_le_bytes());
        metadata.extend(commitment);
        metadata.push(verdict);
        metadata.extend([
            reads.len() as u8,
            spans.len() as u8,
            unique.len() as u8,
            writes.len() as u8,
        ]);
        for read in reads {
            metadata.push(byte(read, "key")?);
            let select = read
                .get("select")
                .ok_or_else(|| bad("missing value select"))?;
            match choice(select)? {
                Choice::Latest => metadata.push(0),
                Choice::Effective(at) => {
                    metadata.push(1);
                    metadata.extend(at.to_le_bytes());
                }
            }
            match seen(read)? {
                None => metadata.push(0),
                Some(((transaction, ordinal), time)) => {
                    metadata.push(1);
                    metadata.extend(transaction.to_le_bytes());
                    metadata.extend(ordinal.to_le_bytes());
                    metadata.extend(time.to_le_bytes());
                }
            }
        }
        for span in spans {
            let pair = span.as_array().ok_or_else(|| bad("invalid value span"))?;
            require(pair.len() == 2, "invalid value span")?;
            metadata.push(raw_byte(&pair[0])?);
            metadata.push(raw_byte(&pair[1])?);
        }
        for key in unique {
            metadata.push(raw_byte(key)?);
        }
        let is_committed = verdict == 1;
        let first_write = total_writes;
        for (write_index, write) in writes.iter().enumerate() {
            let key = byte(write, "key")?;
            let time = write
                .get("time")
                .and_then(Value::as_i64)
                .ok_or_else(|| bad("invalid value write time"))?;
            metadata.push(key);
            metadata.extend(time.to_le_bytes());
            let previous = if is_committed {
                let ordinal = u16::try_from(write_index)
                    .map_err(|_| bad("value write ordinal out of range"))?;
                state.insert(key, (slot, ordinal))
            } else {
                None
            };
            let (transaction, ordinal) = previous.unwrap_or((0, 0));
            metadata.extend(transaction.to_le_bytes());
            metadata.extend(ordinal.to_le_bytes());
            let put = write
                .get("edit")
                .and_then(Value::as_object)
                .filter(|fields| fields.len() == 1)
                .and_then(|fields| fields.get("Put"))
                .and_then(Value::as_str)
                .ok_or_else(|| bad("value edit must be Put"))?;
            require(put.len() == VALUE, "value text must be 472 bytes")?;
            values.extend_from_slice(put.as_bytes());
            total_writes += 1;
        }
        if is_committed {
            committed.push((slot, first_write, writes.len()));
        }
    }
    let metadata_len = metadata.len();
    let writes = values.len() / VALUE;
    let image = join(layout, &values, &metadata);
    let bytes = image.len();
    let packs = packed_roles(&image, k);
    require(
        rows.len() <= u32::MAX as usize,
        "value row count exceeds u32",
    )?;
    require(writes <= u32::MAX as usize, "value write count exceeds u32")?;
    require(
        metadata_len <= u32::MAX as usize,
        "value metadata exceeds u32",
    )?;
    require(bytes <= u32::MAX as usize, "value image exceeds u32")?;
    let rows_digest = digest(&serde_json::to_vec(&rows)?);
    let layout_code = match layout {
        Layout::Dense => 0u8,
        Layout::Aligned => 1,
        Layout::Slack => 2,
    };
    let mut root = Vec::new();
    root.extend_from_slice(b"QDBVAL01");
    root.extend(epoch.to_le_bytes());
    root.extend_from_slice(&domain);
    root.push(layout_code);
    root.push(k as u8);
    root.extend((first as u64).to_le_bytes());
    root.extend((rows.len() as u32).to_le_bytes());
    root.extend((writes as u32).to_le_bytes());
    root.extend((metadata_len as u32).to_le_bytes());
    root.extend((bytes as u32).to_le_bytes());
    root.extend_from_slice(&rows_digest);
    for pack in &packs {
        root.extend_from_slice(&digest(pack));
        for page in pack.as_chunks::<PAGE>().0 {
            root.extend_from_slice(&digest(page));
        }
    }
    *prior = state;
    Ok(Expected {
        root,
        packs,
        committed,
        metadata: metadata_len,
        writes,
        bytes,
    })
}

#[cfg(test)]
mod tests;
