//! Deterministic 160 KiB packetized extents and their semantic validator.
use qoredb_goals::canonical::sha256_hex;
use serde::Serialize;

use super::fixture;
use super::model::Verdict;
use super::oracle::Snapshot;
pub use super::packet::{ChainRow, Coverage, PacketBody, PostingRow, flip, rebuild, retag};
use super::packet::{MAGIC, VERSION, encode_bodies, extent_digest, hex16, role_for, seed_for};
use super::{DOMAIN, EXTENT_BYTES, EXTENTS, HEADER_BYTES, PACKET_BYTES, PACKETS, PAYLOAD_BYTES};

#[derive(Clone, Debug)]
pub struct Spec {
    pub index: usize,
    pub records: Vec<super::model::Intent>,
    pub postings: Vec<PostingRow>,
    pub coverage: Coverage,
    pub chain: ChainRow,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Check {
    pub bytes: u64,
    pub packets: u32,
    pub digests: u32,
    pub body_bytes: u64,
    pub filler_bytes: u64,
    pub semantic: u32,
}

impl Check {
    fn add(&mut self, other: &Check) {
        self.bytes += other.bytes;
        self.packets += other.packets;
        self.digests += other.digests;
        self.body_bytes += other.body_bytes;
        self.filler_bytes += other.filler_bytes;
        self.semantic += other.semantic;
    }
}

pub fn root_chain() -> String {
    sha256_hex(b"qoredb-repair018/extent-root")
}

#[derive(Serialize)]
struct ChainBody<'a> {
    extent: usize,
    cut: u32,
    records: &'a [super::model::Intent],
    postings: &'a [PostingRow],
    coverage: &'a Coverage,
}

fn chain_for(
    index: usize,
    records: &[super::model::Intent],
    postings: &[PostingRow],
    coverage: &Coverage,
    prev: &str,
) -> Result<ChainRow, String> {
    let body = ChainBody {
        extent: index,
        cut: (index + 1) as u32,
        records,
        postings,
        coverage,
    };
    let json = serde_json::to_string(&body).map_err(|e| e.to_string())?;
    Ok(ChainRow {
        prev: prev.to_string(),
        chain: sha256_hex(format!("{prev}|{json}").as_bytes()),
    })
}

fn digest_postings(rows: &[PostingRow]) -> String {
    sha256_hex(
        serde_json::to_string(rows)
            .expect("postings serialize")
            .as_bytes(),
    )
}

pub fn specs_through(upto: usize) -> Result<Vec<Spec>, String> {
    if upto >= EXTENTS {
        return Err(format!("extent index {upto} out of range"));
    }
    let mut snap = Snapshot::empty();
    let mut prev = root_chain();
    let mut out = vec![];
    for index in 0..=upto {
        let records = fixture::cold(index);
        snap.apply_action(&records)?;
        let postings = snap.take_postings();
        let fresh = snap.positions.len() as u32;
        let withdrawals = snap
            .positions
            .iter()
            .filter(|r| r.verdict == Verdict::Policy)
            .count() as u32;
        let coverage = Coverage {
            through: snap.through,
            attempts: snap.attempts,
            fresh,
            retries: snap.attempts - fresh,
            withdrawals,
            postings_digest: digest_postings(&snap.posting_rows()),
        };
        let chain = chain_for(index, &records, &postings, &coverage, &prev)?;
        prev = chain.chain.clone();
        out.push(Spec {
            index,
            records,
            postings,
            coverage,
            chain,
        });
    }
    Ok(out)
}

pub fn spec(index: usize) -> Result<Spec, String> {
    Ok(specs_through(index)?.pop().expect("spec produced"))
}

pub fn build(index: usize) -> Vec<u8> {
    let spec = spec(index).expect("extent index is in range");
    encode_spec(&spec)
}

fn encode_spec(spec: &Spec) -> Vec<u8> {
    let mut bodies = vec![];
    for packet in 0..PACKETS {
        bodies.push(PacketBody {
            extent: spec.index as u16,
            packet: packet as u8,
            role: role_for(packet),
            records: if packet < 3 {
                vec![spec.records[packet].clone()]
            } else {
                vec![]
            },
            postings: if packet == 3 {
                spec.postings.clone()
            } else {
                vec![]
            },
            coverage: if packet == 4 {
                Some(spec.coverage.clone())
            } else {
                None
            },
            chain: if packet == 5 {
                Some(spec.chain.clone())
            } else {
                None
            },
            app_seed: seed_for(spec.index, packet),
        });
    }
    encode_bodies(spec.index, &bodies)
}

pub fn validate_prefix(cold: &[Vec<u8>], upto: usize) -> Result<(Vec<Spec>, Check), String> {
    if cold.len() != EXTENTS {
        return Err(format!(
            "missing extent: expected {EXTENTS}, got {}",
            cold.len()
        ));
    }
    if upto >= EXTENTS {
        return Err(format!("extent index {upto} out of range"));
    }
    let mut snap = Snapshot::empty();
    let mut prev = root_chain();
    let mut specs = vec![];
    let mut total = Check::default();
    for (index, bytes) in cold.iter().take(upto + 1).enumerate() {
        let (spec, check) = validate_one(index, bytes, &prev, &mut snap)?;
        total.add(&check);
        prev = spec.chain.chain.clone();
        specs.push(spec);
    }
    Ok((specs, total))
}

fn validate_one(
    index: usize,
    bytes: &[u8],
    prev: &str,
    snap: &mut Snapshot,
) -> Result<(Spec, Check), String> {
    if bytes.len() != EXTENT_BYTES {
        return Err(format!("extent {index}: length {}", bytes.len()));
    }
    let mut check = Check {
        bytes: EXTENT_BYTES as u64,
        ..Check::default()
    };
    let mut bodies = vec![];
    for packet in 0..PACKETS {
        let start = packet * PACKET_BYTES;
        let head = &bytes[start..start + HEADER_BYTES];
        if &head[..8] != MAGIC || u16::from_le_bytes([head[8], head[9]]) != VERSION {
            return Err(format!("extent {index} packet {packet}: header magic"));
        }
        if u16::from_le_bytes([head[10], head[11]]) as usize != index {
            return Err(format!("extent {index} packet {packet}: wrong extent"));
        }
        if head[12] as usize != packet || head[13] as usize != PACKETS || head[14..16] != [0, 0] {
            return Err(format!("extent {index} packet {packet}: geometry"));
        }
        if u32::from_le_bytes([head[16], head[17], head[18], head[19]]) != DOMAIN {
            return Err(format!("extent {index} packet {packet}: wrong domain"));
        }
        if u32::from_le_bytes([head[20], head[21], head[22], head[23]]) != (index + 1) as u32 {
            return Err(format!("extent {index} packet {packet}: wrong cut"));
        }
        let len = u32::from_le_bytes([head[24], head[25], head[26], head[27]]) as usize;
        if len > PAYLOAD_BYTES - 4 {
            return Err(format!("extent {index} packet {packet}: body length"));
        }
        let payload = &bytes[start + HEADER_BYTES..start + PACKET_BYTES];
        let digest = sha256_hex(payload);
        if head[32..48] != hex16(&digest)[..] {
            return Err(format!("extent {index} packet {packet}: payload digest"));
        }
        check.digests += 1;
        let body = serde_json::from_slice::<PacketBody>(&payload[4..4 + len])
            .map_err(|e| format!("extent {index} packet {packet}: body: {e}"))?;
        if payload[..4] != head[24..28]
            || serde_json::to_vec(&body).map_err(|e| e.to_string())? != payload[4..4 + len]
        {
            return Err(format!("extent {index} packet {packet}: noncanonical body"));
        }
        check.body_bytes += len as u64;
        check.packets += 1;
        if body.extent != index as u16
            || body.packet != packet as u8
            || body.role != role_for(packet)
            || body.app_seed != seed_for(index, packet)
        {
            return Err(format!("extent {index} packet {packet}: body identity"));
        }
        if body.records.len() != u16::from_le_bytes([head[28], head[29]]) as usize
            || body.postings.len() != u16::from_le_bytes([head[30], head[31]]) as usize
        {
            return Err(format!("extent {index} packet {packet}: count mismatch"));
        }
        if body.records.len() != usize::from(packet < 3)
            || (packet != 3 && !body.postings.is_empty())
            || body.coverage.is_some() != (packet == 4)
            || body.chain.is_some() != (packet == 5)
        {
            return Err(format!(
                "extent {index} packet {packet}: packet role payload"
            ));
        }
        let filler_len = PAYLOAD_BYTES - 4 - len;
        let filler = super::packet::filler_for(body.app_seed, filler_len);
        if payload[4 + len..] != filler[..] {
            return Err(format!("extent {index} packet {packet}: opaque data"));
        }
        check.filler_bytes += filler_len as u64;
        bodies.push(body);
    }
    let digest = extent_digest(bytes);
    for packet in 0..PACKETS {
        let start = packet * PACKET_BYTES;
        let stored = &bytes[start + 48..start + 64];
        if stored != hex16(&digest).as_slice() {
            return Err(format!("extent {index} packet {packet}: extent digest"));
        }
    }
    check.digests += PACKETS as u32;
    let mut records = vec![];
    for body in bodies.iter().take(3) {
        records.push(body.records[0].clone());
    }
    if records != fixture::cold(index) {
        return Err(format!("extent {index}: records differ from fixture"));
    }
    check.semantic += 1;
    snap.apply_action(&records)?;
    let expected_postings = snap.take_postings();
    if bodies[3].postings != expected_postings {
        return Err(format!("extent {index}: wrong posting coverage"));
    }
    check.semantic += 1;
    let fresh = snap.positions.len() as u32;
    let withdrawals = snap
        .positions
        .iter()
        .filter(|r| r.verdict == Verdict::Policy)
        .count() as u32;
    let expected = Coverage {
        through: snap.through,
        attempts: snap.attempts,
        fresh,
        retries: snap.attempts - fresh,
        withdrawals,
        postings_digest: digest_postings(&snap.posting_rows()),
    };
    let Some(coverage) = &bodies[4].coverage else {
        return Err(format!("extent {index}: missing coverage"));
    };
    if *coverage != expected {
        return Err(format!("extent {index}: cumulative coverage mismatch"));
    }
    check.semantic += 1;
    let recomputed = chain_for(index, &records, &expected_postings, &expected, prev)?;
    let Some(chain) = &bodies[5].chain else {
        return Err(format!("extent {index}: missing chain"));
    };
    if *chain != recomputed {
        return Err(format!("extent {index}: wrong chain"));
    }
    check.semantic += 1;
    Ok((
        Spec {
            index,
            records,
            postings: expected_postings,
            coverage: expected,
            chain: recomputed,
        },
        check,
    ))
}
