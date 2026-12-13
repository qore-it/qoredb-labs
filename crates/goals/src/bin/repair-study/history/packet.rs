//! Packet layout, deterministic opaque filler and digest sealing for extents.
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::model::Intent;
use super::{DOMAIN, EXTENT_BYTES, HEADER_BYTES, PACKET_BYTES, PACKETS, PAYLOAD_BYTES};

pub(super) const MAGIC: &[u8; 8] = b"QRP18EX\0";
pub(super) const VERSION: u16 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostingRow {
    pub term: String,
    pub positions: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coverage {
    pub through: u32,
    pub attempts: u32,
    pub fresh: u32,
    pub retries: u32,
    pub withdrawals: u32,
    pub postings_digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainRow {
    pub prev: String,
    pub chain: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PacketBody {
    pub extent: u16,
    pub packet: u8,
    pub role: String,
    pub records: Vec<Intent>,
    pub postings: Vec<PostingRow>,
    pub coverage: Option<Coverage>,
    pub chain: Option<ChainRow>,
    pub app_seed: u64,
}

pub(super) fn seed_for(index: usize, packet: usize) -> u64 {
    let mut x = 0x9e37_79b9_7f4a_7c15u64
        ^ ((index as u64) << 16)
        ^ (packet as u64).wrapping_mul(0x2545_f491_4f6c_dd1d)
        ^ DOMAIN as u64;
    for _ in 0..4 {
        x ^= x >> 30;
        x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x ^= x >> 27;
        x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^= x >> 31;
    }
    x
}

pub(super) fn filler_for(seed: u64, len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut x = seed | 1;
    while out.len() < len {
        x ^= x >> 30;
        x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x ^= x >> 27;
        x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^= x >> 31;
        out.push(1 + (x % 255) as u8);
    }
    out
}

pub(super) fn role_for(packet: usize) -> String {
    match packet {
        0..=2 => format!("record-{packet}"),
        3 => "postings".into(),
        4 => "coverage".into(),
        5 => "chain".into(),
        _ => "opaque".into(),
    }
}

pub(super) fn encode_bodies(index: usize, bodies: &[PacketBody]) -> Vec<u8> {
    assert_eq!(bodies.len(), PACKETS, "packet count");
    let mut extent = vec![0u8; EXTENT_BYTES];
    for (packet, body) in bodies.iter().enumerate() {
        let json = serde_json::to_vec(body).expect("packet body serializes");
        assert!(json.len() + 4 <= PAYLOAD_BYTES, "packet body fits");
        let start = packet * PACKET_BYTES;
        let mut head = [0u8; HEADER_BYTES];
        head[..8].copy_from_slice(MAGIC);
        head[8..10].copy_from_slice(&VERSION.to_le_bytes());
        head[10..12].copy_from_slice(&(index as u16).to_le_bytes());
        head[12] = packet as u8;
        head[13] = PACKETS as u8;
        head[16..20].copy_from_slice(&DOMAIN.to_le_bytes());
        head[20..24].copy_from_slice(&((index + 1) as u32).to_le_bytes());
        head[24..28].copy_from_slice(&(json.len() as u32).to_le_bytes());
        head[28..30].copy_from_slice(&(body.records.len() as u16).to_le_bytes());
        head[30..32].copy_from_slice(&(body.postings.len() as u16).to_le_bytes());
        let payload = &mut extent[start + HEADER_BYTES..start + PACKET_BYTES];
        payload[..4].copy_from_slice(&(json.len() as u32).to_le_bytes());
        payload[4..4 + json.len()].copy_from_slice(&json);
        let filler_len = PAYLOAD_BYTES - 4 - json.len();
        payload[4 + json.len()..].copy_from_slice(&filler_for(body.app_seed, filler_len));
        let digest = sha256_hex(payload);
        head[32..48].copy_from_slice(&hex16(&digest));
        extent[start..start + HEADER_BYTES].copy_from_slice(&head);
    }
    let digest = extent_digest(&extent);
    for packet in 0..PACKETS {
        let start = packet * PACKET_BYTES;
        extent[start + 48..start + 64].copy_from_slice(&hex16(&digest));
    }
    extent
}

pub(super) fn hex16(hex: &str) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).expect("hex");
    }
    out
}

pub(super) fn extent_digest(extent: &[u8]) -> String {
    let mut hasher = Sha256::new();
    for packet in 0..PACKETS {
        let start = packet * PACKET_BYTES;
        hasher.update(&extent[start..start + 48]);
        hasher.update([0u8; 16]);
        hasher.update(&extent[start + 64..start + PACKET_BYTES]);
    }
    let mut hex = String::with_capacity(64);
    for byte in hasher.finalize() {
        use std::fmt::Write as _;
        write!(hex, "{byte:02x}").expect("write to String");
    }
    hex
}

pub fn parse_index(bytes: &[u8]) -> Result<usize, String> {
    if bytes.len() != EXTENT_BYTES {
        return Err(format!("extent length {} not {EXTENT_BYTES}", bytes.len()));
    }
    if &bytes[..8] != MAGIC {
        return Err("bad extent magic".into());
    }
    Ok(u16::from_le_bytes([bytes[10], bytes[11]]) as usize)
}

pub fn parse_bodies(bytes: &[u8]) -> Result<(usize, Vec<PacketBody>), String> {
    let index = parse_index(bytes)?;
    let mut bodies = vec![];
    for packet in 0..PACKETS {
        let start = packet * PACKET_BYTES;
        let head = &bytes[start..start + HEADER_BYTES];
        if &head[..8] != MAGIC || u16::from_le_bytes([head[8], head[9]]) != VERSION {
            return Err(format!("packet {packet}: bad header"));
        }
        if u16::from_le_bytes([head[10], head[11]]) as usize != index
            || head[12] as usize != packet
            || head[13] as usize != PACKETS
        {
            return Err(format!("packet {packet}: geometry mismatch"));
        }
        let len = u32::from_le_bytes([head[24], head[25], head[26], head[27]]) as usize;
        if len > PAYLOAD_BYTES - 4 {
            return Err(format!("packet {packet}: body length {len}"));
        }
        let payload = &bytes[start + HEADER_BYTES..start + PACKET_BYTES];
        let body = serde_json::from_slice::<PacketBody>(&payload[4..4 + len])
            .map_err(|e| format!("packet {packet}: body: {e}"))?;
        bodies.push(body);
    }
    Ok((index, bodies))
}

pub fn rebuild(bytes: &[u8], mutate: impl FnOnce(&mut Vec<PacketBody>)) -> Result<Vec<u8>, String> {
    let (index, mut bodies) = parse_bodies(bytes)?;
    mutate(&mut bodies);
    Ok(encode_bodies(index, &bodies))
}

pub fn retag(bytes: &[u8], domain: Option<u32>, cut: Option<u32>) -> Result<Vec<u8>, String> {
    parse_index(bytes)?;
    let mut out = bytes.to_vec();
    for packet in 0..PACKETS {
        let start = packet * PACKET_BYTES;
        if let Some(domain) = domain {
            out[start + 16..start + 20].copy_from_slice(&domain.to_le_bytes());
        }
        if let Some(cut) = cut {
            out[start + 20..start + 24].copy_from_slice(&cut.to_le_bytes());
        }
        out[start + 48..start + 64].fill(0);
    }
    let digest = extent_digest(&out);
    for packet in 0..PACKETS {
        let start = packet * PACKET_BYTES;
        out[start + 48..start + 64].copy_from_slice(&hex16(&digest));
    }
    Ok(out)
}

pub fn flip(bytes: &[u8], offset: usize) -> Result<Vec<u8>, String> {
    let mut out = bytes.to_vec();
    let slot = out.get_mut(offset).ok_or("flip offset")?;
    *slot ^= 0x5a;
    Ok(out)
}
