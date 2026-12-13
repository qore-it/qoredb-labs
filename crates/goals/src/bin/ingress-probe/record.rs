//! Frozen probe schema, rotation order and chronological constraints.
//!
//! Timestamps are nanoseconds elapsed from that round's absolute origin. No
//! transfer time is added and no late wake-up is subtracted.

use qoredb_goals::ingress::{BODY_BYTES, Summary};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "qoredb-ingress/probe/v1";
pub const VERIFY_SCHEMA: &str = "qoredb-ingress/probe-verify/v1";
pub const WIDTHS: [usize; 2] = [8, 16];
pub const PIECES: [usize; 2] = [1, 25];
pub const COMBOS: [(usize, usize); 4] = [(8, 1), (8, 25), (16, 1), (16, 25)];
pub const GENERATIONS: usize = 32;
pub const ROLES: usize = 3;
pub const ISSUER: usize = 0;
pub const OWNER_A: usize = 1;
pub const OWNER_B: usize = 2;
/// Modeled binding debit charged once per arm; never measured as elapsed.
pub const DEBIT_NS: u64 = 160;
/// SHA-256 of the frozen 021 profile, as published in the protocol.
pub const FROZEN_PLAN_SHA256: &str =
    "666964a7bbf268fde6b016e266f910a2766c4d3571483c26651d6d6bd1901fe2";
/// Reject implausible recorded nanoseconds in offline checks.
pub const MAX_NS: u64 = 3_600_000_000_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Probe {
    pub schema: String,
    pub plan_sha256: String,
    pub protocol_sha256: String,
    pub qualification_evidence: bool,
    pub rows: Vec<Row>,
    pub controls: Vec<Control>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub k: u32,
    pub pieces: u32,
    pub generation: u64,
    pub warmup: bool,
    pub local_ns: u64,
    pub joined_ns: u64,
    pub resident_ns: u64,
    pub issuer_ns: u64,
    pub local_debit_ns: u64,
    pub joined_debit_ns: u64,
    pub resident_debit_ns: u64,
    pub issuer_debit_ns: u64,
    pub prepare_ns: u64,
    pub arm_ns: u64,
    pub resident_prepare_ns: u64,
    pub ready_ns: [u64; 2],
    pub compare_ns: [u64; 2],
    pub bind_ns: [u64; 3],
    pub level_ns: [Vec<u64>; 3],
    pub lanes: [Vec<Lane>; 3],
    pub roots: [Root; 3],
    pub owners_agree: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lane {
    pub starts: Vec<u64>,
    pub first_ns: u64,
    pub last_ns: u64,
    pub finish_ns: u64,
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Root {
    pub object: u64,
    pub generation: u64,
    pub start: u32,
    pub len: u32,
    pub count: u32,
    pub head: [u8; 2],
    pub tail: [u8; 2],
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub name: String,
    pub kind: String,
    pub generation: u64,
    pub rejected: bool,
}

impl Root {
    pub fn of(summary: &Summary) -> Self {
        Self {
            object: summary.scope.object,
            generation: summary.scope.generation,
            start: summary.start,
            len: summary.len,
            count: summary.count,
            head: summary.head,
            tail: summary.tail,
            digest: hex(&summary.digest),
        }
    }

    pub fn valid(&self) -> bool {
        self.object != 0
            && self.len != 0
            && self
                .start
                .checked_add(self.len)
                .is_some_and(|end| end <= BODY_BYTES as u32)
            && self.count <= self.len.saturating_sub(2)
            && is_hex(&self.digest)
    }
}

pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(2 * bytes.len());
    for byte in bytes {
        write!(text, "{byte:02x}").expect("writing to a String cannot fail");
    }
    text
}

pub fn is_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub fn piece_bytes(k: usize, pieces: usize) -> u64 {
    (BODY_BYTES / k / pieces) as u64
}

pub fn stripe_bytes(k: usize) -> u64 {
    (BODY_BYTES / k) as u64
}

pub fn depth(k: usize) -> usize {
    k.trailing_zeros() as usize
}

/// Balanced adjacent-pair reduction of one role's summaries.
pub fn fold(mut nodes: Vec<Summary>) -> Result<Summary, String> {
    if nodes.is_empty() || !nodes.len().is_power_of_two() {
        return Err("a reduction needs a non-empty power-of-two node set".into());
    }
    while nodes.len() > 1 {
        for index in 0..nodes.len() / 2 {
            nodes[index] = nodes[2 * index]
                .join(nodes[2 * index + 1])
                .map_err(|message| message.to_string())?;
        }
        nodes.truncate(nodes.len() / 2);
    }
    Ok(nodes[0])
}

pub fn expected_combo(generation: usize, slot: usize) -> (usize, usize) {
    COMBOS[(slot + generation) % COMBOS.len()]
}

/// Scheduled end of piece `j` is `(j + 1) * piece_bytes` for zero-based `j`.
pub fn check_lane(lane: &Lane, k: usize, pieces: usize) -> Result<(), String> {
    let piece = piece_bytes(k, pieces);
    let last_available = piece * pieces as u64;
    if lane.starts.len() != pieces
        || lane.starts.iter().enumerate().any(|(i, &at)| {
            at < (i as u64 + 1) * piece || at > lane.last_ns || i > 0 && at < lane.starts[i - 1]
        })
        || lane.starts[0] > lane.first_ns
        || pieces > 1 && lane.starts[1] < lane.first_ns
    {
        return Err("missing, early or disordered piece access".into());
    }
    if lane.first_ns < piece {
        return Err(format!(
            "lane first {first} is earlier than scheduled {piece}",
            first = lane.first_ns
        ));
    }
    if lane.last_ns < last_available {
        return Err(format!(
            "lane last {last} is earlier than scheduled {last_available}",
            last = lane.last_ns
        ));
    }
    if lane.first_ns > lane.last_ns {
        return Err("lane first is later than its last piece".into());
    }
    if pieces == 1 && lane.first_ns != lane.last_ns {
        return Err("a one-piece lane recorded two different arrivals".into());
    }
    if lane.finish_ns < lane.last_ns {
        return Err("lane finished before its last piece arrived".into());
    }
    for (name, value) in [
        ("first", lane.first_ns),
        ("last", lane.last_ns),
        ("finish", lane.finish_ns),
    ] {
        if value > MAX_NS {
            return Err(format!("lane {name} timestamp {value} is implausible"));
        }
    }
    if !is_hex(&lane.digest) {
        return Err("lane digest is not lowercase SHA-256 hex".into());
    }
    Ok(())
}

pub fn check_order(rows: &[Row]) -> Result<(), String> {
    let expected = GENERATIONS * COMBOS.len();
    if rows.len() != expected {
        return Err(format!(
            "expected {expected} rows, found {found}",
            found = rows.len()
        ));
    }
    for (index, row) in rows.iter().enumerate() {
        let generation = index / COMBOS.len();
        let slot = index % COMBOS.len();
        let (k, pieces) = expected_combo(generation, slot);
        if row.generation != generation as u64 {
            return Err(format!("row {index} is out of generation order"));
        }
        if row.warmup != (generation == 0) {
            return Err(format!("row {index} has the wrong warmup flag"));
        }
        if row.k as usize != k || row.pieces as usize != pieces {
            return Err(format!(
                "row {index} is {wrong}x{wrong_pieces}, expected {k}x{pieces}",
                wrong = row.k,
                wrong_pieces = row.pieces
            ));
        }
    }
    Ok(())
}

pub fn check_chronology(row: &Row) -> Result<(), String> {
    let k = row.k as usize;
    let pieces = row.pieces as usize;
    if !WIDTHS.contains(&k) {
        return Err(format!("unsupported width {k}"));
    }
    if !PIECES.contains(&pieces) {
        return Err(format!("unsupported piece count {pieces}"));
    }
    if !BODY_BYTES.is_multiple_of(k) || !(BODY_BYTES / k).is_multiple_of(pieces) {
        return Err("body does not split into the recorded stripes and pieces".into());
    }
    let levels = depth(k) + 1;
    for role in 0..ROLES {
        if row.lanes[role].len() != k {
            return Err(format!(
                "role {role} has {found} lanes, expected {k}",
                found = row.lanes[role].len()
            ));
        }
        if row.level_ns[role].len() != levels {
            return Err(format!(
                "role {role} has {found} level stamps, expected {levels}",
                found = row.level_ns[role].len()
            ));
        }
        for lane in &row.lanes[role] {
            check_lane(lane, k, pieces)?;
        }
        let mut previous = 0u64;
        for (index, &stamp) in row.level_ns[role].iter().enumerate() {
            if stamp > MAX_NS {
                return Err(format!("role {role} level {index} is implausible"));
            }
            if index > 0 && stamp < previous {
                return Err(format!("role {role} reduction levels go backwards"));
            }
            previous = stamp;
        }
        let latest_finish = row.lanes[role]
            .iter()
            .map(|lane| lane.finish_ns)
            .max()
            .unwrap_or(0);
        if row.level_ns[role][0] < latest_finish {
            return Err(format!("role {role} closed its leaves too early"));
        }
        let ready = if role == ISSUER {
            row.issuer_ns
        } else {
            row.ready_ns[role - 1]
        };
        if ready > MAX_NS || ready < previous {
            return Err(format!("role {role} became ready before its root"));
        }
        if row.bind_ns[role] > ready - previous {
            return Err(format!("role {role} has an implausible binding stamp"));
        }
    }
    for owner in 0..2 {
        if row.compare_ns[owner] < row.ready_ns[owner] {
            return Err("an owner compared before its own root was ready".into());
        }
        if row.compare_ns[owner] < row.issuer_ns {
            return Err("an owner compared without the issuer root".into());
        }
    }
    let local = row.compare_ns[0].max(row.compare_ns[1]);
    if row.local_ns != local {
        return Err("local elapsed is not the later owner comparison".into());
    }
    if row.joined_ns < row.issuer_ns || row.joined_ns < row.ready_ns[0].max(row.ready_ns[1]) {
        return Err("the issuer compared before both owner roots were ready".into());
    }
    for (name, value) in [
        ("local", row.local_ns),
        ("joined", row.joined_ns),
        ("resident", row.resident_ns),
        ("issuer", row.issuer_ns),
        ("first comparison", row.compare_ns[0]),
        ("second comparison", row.compare_ns[1]),
        ("first owner", row.ready_ns[0]),
        ("second owner", row.ready_ns[1]),
    ] {
        if value > MAX_NS {
            return Err(format!("the {name} stamp {value} is implausible"));
        }
    }
    if row.arm_ns == 0
        || row.arm_ns > MAX_NS
        || row.prepare_ns == 0
        || row.prepare_ns > MAX_NS
        || row.resident_prepare_ns == 0
        || row.resident_prepare_ns > row.prepare_ns
    {
        return Err("the resident preparation stamps are not chronological".into());
    }
    for (measured, debited, model) in [
        (row.local_ns, row.local_debit_ns, "local"),
        (row.joined_ns, row.joined_debit_ns, "joined"),
        (row.resident_ns, row.resident_debit_ns, "resident"),
        (row.issuer_ns, row.issuer_debit_ns, "issuer"),
    ] {
        if debited != measured.saturating_add(DEBIT_NS) {
            return Err(format!(
                "{model} does not carry exactly the {DEBIT_NS} ns debit"
            ));
        }
    }
    Ok(())
}
