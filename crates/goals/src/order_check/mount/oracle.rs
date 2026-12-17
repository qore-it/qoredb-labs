//! Independently build the expected D049 mounted root and role files.
use crate::order_check::{Result, bad, require};
use serde_json::Value;
use sha2::{Digest, Sha256};

const PAGE: usize = 4096;

pub(super) struct Expected {
    pub root: Vec<u8>,
    pub packs: Vec<Vec<u8>>,
    pub hit_pages: Vec<usize>,
    pub feed_pages: Vec<usize>,
    pub retry_pages: Vec<usize>,
}

struct Row {
    id: u64,
    start: usize,
    len: usize,
    stamp: [u8; 32],
    verdict: u8,
    committed: bool,
    keys: Vec<(u8, i64)>,
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn hex32(value: &str) -> Result<[u8; 32]> {
    require(
        value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "invalid mounted digest",
    )?;
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[i * 2..i * 2 + 2], 16)
            .map_err(|_| bad("invalid mounted digest"))?;
    }
    Ok(out)
}

fn verdict_code(name: &str) -> Result<u8> {
    match name {
        "Committed" => Ok(1),
        "ReadOnly" => Ok(2),
        "Conflict" => Ok(3),
        "Exists" => Ok(4),
        "Policy" => Ok(5),
        _ => Err(bad("unknown outcome verdict")),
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

fn parse(records: &[Vec<u8>]) -> Result<(Vec<Row>, u64, [u8; 32])> {
    require(!records.is_empty(), "missing mounted records")?;
    let mut rows = Vec::new();
    let mut offset = 0usize;
    let mut tip_slot = 0u64;
    let mut tip_digest = [0u8; 32];
    for record in records {
        require(
            record.len() >= PAGE && record.len().is_multiple_of(PAGE),
            "record is not page aligned",
        )?;
        let raw_len = u32::from_le_bytes([record[0], record[1], record[2], record[3]]) as usize;
        require(
            raw_len > 0 && raw_len <= PAGE - 4,
            "invalid record directory length",
        )?;
        let directory: Value = serde_json::from_slice(&record[4..4 + raw_len])?;
        let requests = directory["requests"]
            .as_array()
            .ok_or_else(|| bad("missing directory requests"))?;
        require(requests.len() == 8, "record must have eight requests")?;
        let keys = directory["keys"]
            .as_array()
            .ok_or_else(|| bad("missing directory keys"))?;
        let mut grouped: Vec<Vec<(u64, u8, i64)>> = vec![Vec::new(); 8];
        for entry in keys {
            let fields = entry
                .as_array()
                .ok_or_else(|| bad("invalid directory key"))?;
            require(fields.len() == 4, "invalid directory key")?;
            let key = fields[0]
                .as_u64()
                .ok_or_else(|| bad("invalid directory key"))?;
            require(key <= u8::MAX as u64, "invalid directory key")?;
            let time = fields[1]
                .as_i64()
                .ok_or_else(|| bad("invalid directory time"))?;
            let input = fields[2]
                .as_u64()
                .ok_or_else(|| bad("invalid directory input"))?;
            let ordinal = fields[3]
                .as_u64()
                .ok_or_else(|| bad("invalid directory ordinal"))?;
            require(input < 8, "invalid directory input")?;
            grouped[input as usize].push((ordinal, key as u8, time));
        }
        let body = &record[PAGE..];
        for (input, request) in requests.iter().enumerate() {
            let fields = request
                .as_array()
                .ok_or_else(|| bad("invalid request row"))?;
            require(fields.len() == 5, "invalid request row")?;
            let id = fields[0]
                .as_u64()
                .ok_or_else(|| bad("invalid request id"))?;
            let start = fields[1]
                .as_u64()
                .ok_or_else(|| bad("invalid request start"))?;
            let len = fields[2]
                .as_u64()
                .ok_or_else(|| bad("invalid request length"))?;
            let verdict_name = fields[4]
                .as_str()
                .ok_or_else(|| bad("invalid request verdict"))?;
            let verdict = verdict_code(verdict_name)?;
            require(
                len > 0 && len <= u16::MAX as u64,
                "invalid transcript length",
            )?;
            let start = usize::try_from(start).map_err(|_| bad("invalid request start"))?;
            let len = len as usize;
            let end = start
                .checked_add(len)
                .ok_or_else(|| bad("invalid transcript span"))?;
            require(end <= body.len(), "transcript outside record body")?;
            let absolute = offset
                .checked_add(PAGE)
                .and_then(|value| value.checked_add(start))
                .ok_or_else(|| bad("invalid transcript offset"))?;
            require(
                absolute <= u32::MAX as usize,
                "transcript offset out of range",
            )?;
            let stamp = digest(&body[start..end]);
            let mut write_pairs = Vec::new();
            if verdict == 1 {
                let mut entries = grouped[input].clone();
                entries.sort_unstable_by_key(|entry| entry.0);
                require(entries.len() <= u8::MAX as usize, "too many committed keys")?;
                write_pairs.extend(entries.into_iter().map(|(_, key, time)| (key, time)));
            }
            rows.push(Row {
                id,
                start: absolute,
                len,
                stamp,
                verdict,
                committed: verdict == 1,
                keys: write_pairs,
            });
        }
        tip_slot = directory["tip"]["slot"]
            .as_u64()
            .ok_or_else(|| bad("missing tip slot"))?;
        tip_digest = hex32(
            directory["tip"]["digest"]
                .as_str()
                .ok_or_else(|| bad("missing tip digest"))?,
        )?;
        offset += record.len();
    }
    Ok((rows, tip_slot, tip_digest))
}

fn pages(start: usize, len: usize, out: &mut Vec<usize>) {
    out.extend((start / PAGE)..((start + len).div_ceil(PAGE)));
}

pub(super) fn build(
    domain: [u8; 16],
    k: usize,
    epoch: u64,
    records: &[Vec<u8>],
) -> Result<Expected> {
    require((1..=4).contains(&k), "invalid mount width")?;
    let (rows, tip_slot, tip_digest) = parse(records)?;
    require(
        tip_slot == rows.len() as u64,
        "tip slot differs from records",
    )?;
    let file = records.concat();
    require(file.len() <= u32::MAX as usize, "mounted log too large")?;
    require(
        file.len().is_multiple_of(PAGE),
        "mounted log is not page aligned",
    )?;
    let page_count = file.len() / PAGE;
    let page_hashes: Vec<_> = file
        .as_chunks::<PAGE>()
        .0
        .iter()
        .map(|page| digest(page))
        .collect();
    let stripe_count = page_count.div_ceil(k);
    let mut stripe_hashes = Vec::with_capacity(stripe_count);
    let packs = if k == 1 {
        stripe_hashes.extend(page_hashes.iter().copied());
        vec![file.clone(); 3]
    } else {
        let mut data: Vec<Vec<u8>> = (0..k)
            .map(|_| Vec::with_capacity(stripe_count * PAGE))
            .collect();
        let mut parity = Vec::with_capacity(stripe_count * PAGE);
        let mut weighted = Vec::with_capacity(stripe_count * PAGE);
        let mut coefficients = Vec::with_capacity(k);
        let mut coefficient = 1u8;
        for _ in 0..k {
            coefficients.push(coefficient);
            coefficient = gf_mul(coefficient, 2);
        }
        for stripe in 0..stripe_count {
            let mut transposed = vec![0u8; k * PAGE];
            for lane in 0..k {
                let index = stripe * k + lane;
                if index < page_count {
                    let page = &file[index * PAGE..(index + 1) * PAGE];
                    for (byte, &value) in page.iter().enumerate() {
                        transposed[byte * k + lane] = value;
                    }
                }
            }
            stripe_hashes.push(digest(&transposed));
            for lane in 0..k {
                data[lane].extend((0..PAGE).map(|byte| transposed[byte * k + lane]));
            }
            for byte in 0..PAGE {
                let mut plain = 0u8;
                let mut xor_weighted = 0u8;
                for lane in 0..k {
                    let value = transposed[byte * k + lane];
                    plain ^= value;
                    xor_weighted ^= gf_mul(coefficients[lane], value);
                }
                parity.push(plain);
                weighted.push(xor_weighted);
            }
        }
        data.push(parity);
        data.push(weighted);
        data
    };
    let mut root = Vec::with_capacity(PAGE);
    root.extend_from_slice(b"QDBMNT01");
    root.extend(epoch.to_le_bytes());
    root.extend_from_slice(&domain);
    for value in [1u64, 2u64, tip_slot] {
        root.extend(value.to_le_bytes());
    }
    root.extend_from_slice(&tip_digest);
    root.extend_from_slice(&[10u8, 20, 30]);
    root.push(k as u8);
    root.extend((file.len() as u32).to_le_bytes());
    root.extend_from_slice(&digest(&file));
    for pack in &packs {
        root.extend_from_slice(&digest(pack));
    }
    for hash in &page_hashes {
        root.extend_from_slice(hash);
    }
    for hash in &stripe_hashes {
        root.extend_from_slice(hash);
    }
    for row in &rows {
        root.extend(row.id.to_le_bytes());
        root.extend((row.start as u32).to_le_bytes());
        root.extend((row.len as u16).to_le_bytes());
        root.extend_from_slice(&row.stamp);
        root.push(row.verdict);
        root.push(row.keys.len() as u8);
        for &(key, time) in &row.keys {
            root.push(key);
            root.extend(time.to_le_bytes());
        }
    }
    require(root.len() <= PAGE, "mounted root exceeds one page")?;
    root.resize(PAGE, 0);

    let end = rows.len();
    let probe_keys: Vec<u8> = (0..48).chain(128..176).chain([63, 254]).collect();
    let select_times = [i64::MAX, 1, 10];
    let mut hit_pages = Vec::new();
    let mut feed_pages = Vec::new();
    let mut retry_pages = Vec::new();
    for through in 0..=end {
        for &key in &probe_keys {
            for &at in &select_times {
                for row in &rows[..through] {
                    if row.committed
                        && row
                            .keys
                            .iter()
                            .any(|&(candidate, time)| candidate == key && time <= at)
                    {
                        pages(row.start, row.len, &mut hit_pages);
                        break;
                    }
                }
            }
        }
    }
    for (index, row) in rows.iter().enumerate() {
        if row.committed {
            for _ in index + 1..=end {
                pages(row.start, row.len, &mut feed_pages);
            }
        }
        pages(row.start, row.len, &mut retry_pages);
        pages(row.start, row.len, &mut retry_pages);
    }
    Ok(Expected {
        root,
        packs,
        hit_pages,
        feed_pages,
        retry_pages,
    })
}

#[cfg(test)]
mod tests;
