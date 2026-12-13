//! Fixed ingress fixtures, bindings, ordered feed, answers and guards.

use qoredb_goals::canonical::sha256_hex;
pub use qoredb_goals::ingress::{BODY_BYTES, stripe};
use qoredb_goals::ingress::{Scope, Summary, body};
use serde::{Deserialize, Serialize};

pub const K: usize = 8;
pub const WIDTH: usize = BODY_BYTES / K;
pub const PIECES: usize = 5;
pub const PIECE: usize = WIDTH / PIECES;
pub const OBJECT: u64 = 7;
pub const PRIOR_GENERATION: u64 = 20;
pub const TARGET_GENERATION: u64 = 21;
pub const PRIOR_POLICY: u64 = 1;
pub const CURRENT_POLICY: u64 = 2;
pub const PRIOR_EPOCH: u64 = 6;
pub const CURRENT_EPOCH: u64 = 7;
pub const PRIOR_ORDER: u64 = 1;
pub const TARGET_ORDER: u64 = 2;
pub const ISSUER_ACTOR: u64 = 1;
pub const TARGET_ACTOR: u64 = 2;
pub const REPLAY_CAP: u64 = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Layout {
    #[serde(rename = "Joined")]
    Joined,
    #[serde(rename = "Local")]
    Local,
    #[serde(rename = "Resident")]
    Resident,
}

impl Layout {
    pub fn name(self) -> &'static str {
        match self {
            Layout::Joined => "Joined",
            Layout::Local => "Local",
            Layout::Resident => "Resident",
        }
    }
    pub const ALL: [Layout; 3] = [Layout::Joined, Layout::Local, Layout::Resident];
    pub fn pinned(self) -> bool {
        self == Layout::Resident
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Cut {
    #[serde(rename = "Assembly")]
    Assembly,
    #[serde(rename = "Ready")]
    Ready,
    #[serde(rename = "One")]
    One,
    #[serde(rename = "Both")]
    Both,
    #[serde(rename = "Reply")]
    Reply,
}

impl Cut {
    pub fn name(self) -> &'static str {
        match self {
            Cut::Assembly => "Assembly",
            Cut::Ready => "Ready",
            Cut::One => "One",
            Cut::Both => "Both",
            Cut::Reply => "Reply",
        }
    }
    pub const ALL: [Cut; 5] = [Cut::Assembly, Cut::Ready, Cut::One, Cut::Both, Cut::Reply];
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    #[serde(rename = "Seam")]
    Seam,
    #[serde(rename = "Empty")]
    Empty,
}

impl Shape {
    pub fn name(self) -> &'static str {
        match self {
            Shape::Seam => "Seam",
            Shape::Empty => "Empty",
        }
    }
    pub const ALL: [Shape; 2] = [Shape::Seam, Shape::Empty];
}

/// Every `aba` is removed, so a complete posting can legitimately count zero.
fn strip_matches(data: &mut [u8]) {
    let mut i = 0;
    while i + 2 < data.len() {
        if &data[i..i + 3] == b"aba" {
            data[i + 1] = b'c';
        }
        i += 1;
    }
}

/// Seam has seven matches that cross the eight stripe boundaries and none inside
/// a stripe or piece. Empty has none, but eight complete packets.
pub fn fixture(shape: Shape) -> Vec<u8> {
    let mut data = body(TARGET_GENERATION);
    strip_matches(&mut data);
    if shape == Shape::Seam {
        for boundary in (WIDTH..BODY_BYTES).step_by(WIDTH) {
            data[boundary - 3] = b'c';
            data[boundary + 1] = b'c';
            data[boundary - 2..boundary + 1].copy_from_slice(b"aba");
        }
    }
    data
}

pub fn packet_slices(data: &[u8]) -> Vec<&[u8]> {
    data.as_chunks::<WIDTH>()
        .0
        .iter()
        .map(|chunk| chunk.as_slice())
        .collect()
}

pub fn offsets(bytes: &[u8]) -> Vec<u32> {
    (2..bytes.len())
        .filter(|&i| &bytes[i - 2..i + 1] == b"aba")
        .map(|i| (i - 2) as u32)
        .collect()
}

pub fn offsets_sha256(found: &[u32]) -> String {
    let mut raw = Vec::with_capacity(found.len() * 4);
    for offset in found {
        raw.extend_from_slice(&offset.to_le_bytes());
    }
    sha256_hex(&raw)
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Answer {
    Match {
        count: u32,
        offsets_sha256: String,
        first: u32,
        last: u32,
    },
    Miss {
        count: u32,
        offsets_sha256: String,
    },
    Unknown {
        reason: String,
    },
}

impl Answer {
    pub fn of(bytes: &[u8]) -> Self {
        if bytes.len() != BODY_BYTES {
            return Answer::unknown("incomplete_coverage");
        }
        let found = offsets(bytes);
        let count = found.len() as u32;
        let digest = offsets_sha256(&found);
        if count == 0 {
            Answer::Miss {
                count,
                offsets_sha256: digest,
            }
        } else {
            Answer::Match {
                count,
                offsets_sha256: digest,
                first: found[0],
                last: found[found.len() - 1],
            }
        }
    }
    pub fn unknown(reason: &str) -> Self {
        Answer::Unknown {
            reason: reason.to_string(),
        }
    }
    pub fn is_miss(&self) -> bool {
        matches!(self, Answer::Miss { .. })
    }
    pub fn count(&self) -> Option<u32> {
        match self {
            Answer::Match { count, .. } | Answer::Miss { count, .. } => Some(*count),
            Answer::Unknown { .. } => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Activation {
    pub object: u64,
    pub generation: u64,
    pub policy: u64,
    pub epoch: u64,
    pub order: u64,
    pub actor: u64,
    pub retry: String,
    pub predecessor: String,
}

impl Activation {
    pub fn bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("activation serializes")
    }
    pub fn sha256(&self) -> String {
        sha256_hex(&self.bytes())
    }
    pub fn authority_tag(&self) -> String {
        let mut raw = b"qoredb-ingress/authority/v1\0".to_vec();
        raw.extend_from_slice(&self.bytes());
        sha256_hex(&raw)
    }
}

pub fn prior_activation() -> Activation {
    Activation {
        object: OBJECT,
        generation: PRIOR_GENERATION,
        policy: PRIOR_POLICY,
        epoch: PRIOR_EPOCH,
        order: PRIOR_ORDER,
        actor: ISSUER_ACTOR,
        retry: sha256_hex(b"qoredb-ingress/retry/v1\0prior"),
        predecessor: sha256_hex(b"qoredb-ingress/predecessor/v1\0genesis"),
    }
}

pub fn target_retry() -> String {
    sha256_hex(b"qoredb-ingress/retry/v1\0target")
}

pub fn target_activation() -> Activation {
    Activation {
        object: OBJECT,
        generation: TARGET_GENERATION,
        policy: CURRENT_POLICY,
        epoch: CURRENT_EPOCH,
        order: TARGET_ORDER,
        actor: TARGET_ACTOR,
        retry: target_retry(),
        predecessor: prior_activation().sha256(),
    }
}

pub fn scope(generation: u64) -> Scope {
    Scope {
        object: OBJECT,
        generation,
    }
}

pub fn prior_bytes() -> Vec<u8> {
    body(PRIOR_GENERATION)
}

pub struct Rooted {
    pub root: Summary,
    pub leaf_roots: Vec<Summary>,
}

impl Rooted {
    pub fn root_sha256(&self) -> String {
        sha256_hex(&self.root.wire())
    }
}

/// Recompute every packet and the joined projection from stored bytes.
pub fn root_packets(generation: u64, packets: &[Vec<u8>]) -> Result<Rooted, String> {
    if packets.len() != K {
        return Err(format!("packet count {} is not {K}", packets.len()));
    }
    let scope = scope(generation);
    let mut nodes = Vec::with_capacity(K);
    for (index, packet) in packets.iter().enumerate() {
        if packet.len() != WIDTH {
            return Err(format!("packet {index} has {} bytes", packet.len()));
        }
        nodes.push(
            stripe(scope, (index * WIDTH) as u32, packet)
                .map_err(|error| format!("packet {index}: {error}"))?,
        );
    }
    let leaf_roots = nodes.clone();
    let root = join_all(nodes)?;
    Ok(Rooted { root, leaf_roots })
}

pub fn join_all(mut nodes: Vec<Summary>) -> Result<Summary, String> {
    if nodes.is_empty() || !nodes.len().is_power_of_two() {
        return Err("projection is not a non-empty power of two".into());
    }
    while nodes.len() > 1 {
        let mut next = Vec::with_capacity(nodes.len() / 2);
        for pair in nodes.as_chunks::<2>().0 {
            next.push(pair[0].join(pair[1]).map_err(str::to_string)?);
        }
        nodes = next;
    }
    Ok(nodes.remove(0))
}

pub fn concat(packets: &[Vec<u8>]) -> Option<Vec<u8>> {
    if packets.len() != K || packets.iter().any(|packet| packet.len() != WIDTH) {
        return None;
    }
    let mut data = Vec::with_capacity(BODY_BYTES);
    for packet in packets {
        data.extend_from_slice(packet);
    }
    (data.len() == BODY_BYTES).then_some(data)
}

pub fn packets_answer(packets: &[Vec<u8>]) -> Answer {
    match concat(packets) {
        Some(data) => Answer::of(&data),
        None => Answer::unknown("missing_packet"),
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FeedEntry {
    pub seq: u64,
    pub object: u64,
    pub generation: u64,
    pub root_sha256: String,
    pub activation_sha256: String,
    pub policy: u64,
    pub epoch: u64,
}

pub fn feed_sha256(entries: &[FeedEntry]) -> String {
    sha256_hex(&serde_json::to_vec(entries).expect("feed serializes"))
}

pub fn check_feed(
    entries: &[FeedEntry],
    prior: &Activation,
    target: Option<&Activation>,
) -> Result<(), String> {
    if entries.is_empty() {
        return Err("empty feed".into());
    }
    for (index, entry) in entries.iter().enumerate() {
        if entry.seq != index as u64 + 1 {
            return Err(format!("feed sequence {} is out of order", entry.seq));
        }
        if index > 0 && entry.epoch < entries[index - 1].epoch {
            return Err("feed epoch moved backwards".into());
        }
        if index > 0 && entry.policy < entries[index - 1].policy {
            return Err("feed policy moved backwards".into());
        }
    }
    if entries[0].activation_sha256 != prior.sha256()
        || entries[0].generation != prior.generation
        || entries[0].object != prior.object
        || entries[0].policy != prior.policy
        || entries[0].epoch != prior.epoch
    {
        return Err("feed does not start at the acknowledged predecessor".into());
    }
    match target {
        None if entries.len() == 1 => Ok(()),
        None => Err("feed holds an unadmitted target".into()),
        Some(target) => {
            if entries.len() != 2
                || entries[1].activation_sha256 != target.sha256()
                || entries[1].generation != target.generation
                || entries[1].object != target.object
                || entries[1].policy != target.policy
                || entries[1].epoch != target.epoch
                || target.predecessor != prior.sha256()
                || target.order != prior.order + 1
            {
                return Err("target is missing or disagrees with its predecessor".into());
            }
            Ok(())
        }
    }
}

pub fn guard_activation(
    activation: &Activation,
    expected: &Activation,
    current_policy: u64,
    current_epoch: u64,
    authorized: &[u64],
    pinned_generation: Option<u64>,
) -> Result<(), String> {
    if activation.policy != current_policy {
        return Err("stale_policy".into());
    }
    if activation.epoch > current_epoch {
        return Err("completed_after_epoch".into());
    }
    if activation.epoch != current_epoch {
        return Err("stale_epoch".into());
    }
    if !authorized.contains(&activation.actor) {
        return Err("wrong_authority".into());
    }
    if let Some(pinned) = pinned_generation
        && activation.generation != pinned
    {
        return Err("changed_generation".into());
    }
    if activation != expected {
        return Err("changed_intent".into());
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FrameSpec {
    pub generation: u64,
    pub activation: Activation,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CaseFile {
    pub schema: String,
    pub layout: Layout,
    pub plan_sha256: String,
    pub protocol_sha256: String,
    pub k: usize,
    pub prior: FrameSpec,
    pub target: FrameSpec,
    pub current_policy: u64,
    pub current_epoch: u64,
    pub authorized_actors: Vec<u64>,
}

pub fn validate_case(case: &CaseFile) -> Result<(), String> {
    let expected = case_file(
        case.layout,
        &sha256_hex(crate::PLAN),
        &sha256_hex(crate::PROTOCOL),
    );
    if *case != expected {
        return Err("scope, predecessor or grant differs from the admitted case".into());
    }
    Ok(())
}

pub fn case_file(layout: Layout, plan: &str, protocol: &str) -> CaseFile {
    CaseFile {
        schema: "qoredb-ingress/case/v1".into(),
        layout,
        plan_sha256: plan.into(),
        protocol_sha256: protocol.into(),
        k: K,
        prior: FrameSpec {
            generation: PRIOR_GENERATION,
            activation: prior_activation(),
        },
        target: FrameSpec {
            generation: TARGET_GENERATION,
            activation: target_activation(),
        },
        current_policy: CURRENT_POLICY,
        current_epoch: CURRENT_EPOCH,
        authorized_actors: vec![ISSUER_ACTOR, TARGET_ACTOR],
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
