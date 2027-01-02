//! Twin fixed mirrored banks and encoded Basin window validation.
use super::super::{fairway, protocol, scratch};
use serde_json::Value;
use std::{fs, path::Path};

pub(super) const BANK_SIZE: usize = 2_105_344;
const HEADER: usize = 84;
const CHECK: usize = 64;
const MAGIC: &[u8; 8] = b"CATBANK1";

#[derive(Clone, Debug)]
pub(super) struct Bank {
    pub slot: usize,
    pub serial: u64,
    pub prev: String,
    pub payload: Vec<u8>,
    pub checksum: String,
    pub active_len: usize,
}

fn lower_hex(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

pub(super) fn parse_bank(raw: &[u8], slot: usize) -> Result<Bank, &'static str> {
    if raw.len() != BANK_SIZE {
        return Err("bank size");
    }
    if &raw[..8] != MAGIC {
        return Err("bank magic");
    }
    let serial = u64::from_le_bytes(raw[8..16].try_into().unwrap());
    let prev_bytes = &raw[16..80];
    if !lower_hex(prev_bytes) {
        return Err("bank previous digest");
    }
    let prev = std::str::from_utf8(prev_bytes).unwrap().to_owned();
    let length = u32::from_le_bytes(raw[80..84].try_into().unwrap()) as usize;
    if length == 0 || length as u64 > fairway::MAX_SELECTION_BYTES {
        return Err("bank payload length");
    }
    let end = HEADER.checked_add(length).ok_or("bank payload length")?;
    let total = end.checked_add(CHECK).ok_or("bank payload length")?;
    if total > BANK_SIZE {
        return Err("bank payload length");
    }
    let checksum_bytes = &raw[end..total];
    if !lower_hex(checksum_bytes) {
        return Err("bank checksum");
    }
    let checksum = std::str::from_utf8(checksum_bytes).unwrap().to_owned();
    if protocol(&raw[..end]) != checksum {
        return Err("bank checksum");
    }
    Ok(Bank {
        slot,
        serial,
        prev,
        payload: raw[HEADER..end].to_vec(),
        checksum,
        active_len: total,
    })
}

pub(super) fn verify_pair(raw: &[u8], expected_latest: u64) -> Result<(Bank, Bank), &'static str> {
    if raw.len() != BANK_SIZE * 2 {
        return Err("bank file size");
    }
    let first = parse_bank(&raw[..BANK_SIZE], 0)?;
    let second = parse_bank(&raw[BANK_SIZE..], 1)?;
    for bank in [&first, &second] {
        if bank.serial % 2 != bank.slot as u64 {
            return Err("bank slot");
        }
    }
    let (latest, prior) = if first.serial > second.serial {
        (&first, &second)
    } else {
        (&second, &first)
    };
    if latest.serial == prior.serial {
        return Err("bank serial repeat");
    }
    if Some(latest.serial) != prior.serial.checked_add(1) {
        return Err("bank serial gap");
    }
    if latest.serial != expected_latest {
        return Err("bank latest serial");
    }
    if latest.prev != prior.checksum {
        return Err("bank link");
    }
    Ok((latest.clone(), prior.clone()))
}

fn next_field<'a>(input: &mut &'a [u8], cap: usize) -> &'a [u8] {
    let (size, value) = input.split_at(4);
    let len = u32::from_le_bytes(size.try_into().unwrap()) as usize;
    assert!((1..=cap).contains(&len));
    let (bytes, rest) = value.split_at(len);
    *input = rest;
    bytes
}

fn check_window(dir: &Path, raw: &[u8], run: &Value) -> Value {
    assert!((73..=fairway::MAX_SELECTION_BYTES).contains(&(raw.len() as u64)));
    let (data, checksum) = raw.split_at(raw.len() - 64);
    assert_eq!(protocol(data).as_bytes(), checksum);
    let mut input = data.strip_prefix(b"Basin01\n").unwrap();
    let head: Value = serde_json::from_slice(next_field(&mut input, 1024)).unwrap();
    assert_eq!(head, scratch::load(dir, "checked.json"));
    assert_eq!(head.as_object().unwrap().len(), 2);
    let mut records = vec![];
    while !input.is_empty() {
        assert!(records.len() < fairway::MAX_RECORDS as usize);
        records.push(next_field(&mut input, 262144));
    }
    let num = |key: &str| run[key].as_u64().unwrap();
    assert!((2..=num("max_records")).contains(&(records.len() as u64)));
    let mut expected = head["tip"].clone();
    for body in records.into_iter().rev() {
        assert_eq!(expected["hash"], protocol(body));
        let row: Value = serde_json::from_slice(body).unwrap();
        assert!(!row["rows"].as_array().unwrap().is_empty());
        assert_eq!(row["prior"]["base"], expected["base"]);
        assert_eq!(row["prior"]["n"].as_u64().unwrap() + 1, expected["n"]);
        expected = row["prior"].clone();
    }
    let seal = dir.join("sealed/overlay");
    assert!(seal.metadata().unwrap().len() <= 256 << 20);
    assert_eq!(head["seal"]["hash"], protocol(&fs::read(seal).unwrap()));
    head
}

pub(super) fn check_selection(dir: &Path, row: &Value) -> Value {
    let path = dir.join("selection/banks");
    let metadata = fs::symlink_metadata(&path).unwrap();
    assert!(metadata.file_type().is_file());
    assert_eq!(metadata.len(), (BANK_SIZE * 2) as u64);
    let raw = fs::read(&path).unwrap();
    let extra = row["extra_switch"].as_bool().unwrap();
    let expected_latest = 2049 + u64::from(extra);
    let (latest, previous) = verify_pair(&raw, expected_latest).expect("catamaran banks");
    let field = |name: &str| row[name].as_u64().unwrap();
    let total = field("selection_bytes") + field("extra_switch_bytes");
    let initial = expected_initial_bytes(row["base"].as_str().unwrap());
    assert_eq!(field("initial_bytes"), initial);
    assert_eq!(field("witness_bytes"), 0);
    assert!(total > 2 * (field("change_bytes") + field("copied_forward_bytes")));
    assert!(total <= 2 * (expected_latest - 1) * BANK_SIZE as u64);
    // Each slot is read at most twice: the final one has not been read
    // by a successor, its predecessor only once, as was the oldest seed.
    assert_eq!(
        field("prior_read_bytes") + 2 * (2 * latest.active_len + previous.active_len) as u64,
        2 * total + 3 * initial / 2
    );
    if extra {
        assert_eq!(field("extra_switch_bytes"), 2 * latest.active_len as u64);
    }
    check_window(dir, &latest.payload, row)
}

pub(super) fn initial_payload(base: &str) -> Vec<u8> {
    let header = format!(r#"{{"tip":{{"base":"{base}","n":0,"hash":"{base}"}},"seal":null}}"#);
    let mut out = b"Basin01\n".to_vec();
    out.extend((header.len() as u32).to_le_bytes());
    out.extend_from_slice(header.as_bytes());
    let digest = protocol(&out);
    out.extend_from_slice(digest.as_bytes());
    out
}

pub(super) fn initial_envelope_len(base: &str) -> u64 {
    HEADER as u64 + initial_payload(base).len() as u64 + CHECK as u64
}

pub(super) fn expected_initial_bytes(base: &str) -> u64 {
    4 * initial_envelope_len(base)
}
