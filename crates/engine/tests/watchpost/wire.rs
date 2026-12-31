use qoredb::{Cut, StoreId, StoreInfo, TransactionOutcome};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
pub const SNAP_SCHEMA: &str = "qoredb-labs/watchpost-snapshot/v1";
pub const BASE_SCHEMA: &str = "qoredb-labs/watchpost-base/v1";
pub const TIP_SCHEMA: &str = "qoredb-labs/watchpost-tip/v1";
pub const WITNESS_SCHEMA: &str = "qoredb-labs/watchpost-witness/v1";
pub type Refusal = &'static str;
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(&mut text, "{byte:02x}").unwrap();
    }
    text
}
pub fn digest_json<T: Serialize>(value: &T) -> String {
    sha256_hex(&serde_json::to_vec(value).unwrap())
}
fn need(ok: bool, why: Refusal) -> Result<(), Refusal> {
    ok.then_some(()).ok_or(why)
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub head: u64,
    pub events: u64,
    pub records: usize,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Captured {
    pub info: StoreInfo,
    pub feed_sha256: String,
    pub retry_sha256: String,
    pub consumer_acknowledged: u64,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BaseSnapshot {
    pub schema: String,
    pub cut: Cut,
    pub state: Captured,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Effect {
    pub index: u64,
    pub store_id: StoreId,
    pub request_id: String,
    pub outcome: Option<TransactionOutcome>,
    pub acknowledged: Option<u64>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tip {
    pub schema: String,
    pub base_sha256: String,
    pub records_sha256: String,
    pub contents_sha256: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub schema: String,
    pub base: BaseSnapshot,
    pub generation: u64,
    pub state: Captured,
    pub records: Vec<Effect>,
    pub tip: Tip,
}
fn contents_hash(s: &Snapshot, base_sha: &str, records_sha: &str) -> String {
    digest_json(&(
        s.state.info.store_id,
        s.state.info,
        &s.state.feed_sha256,
        &s.state.retry_sha256,
        s.state.consumer_acknowledged,
        s.position(),
        base_sha,
        records_sha,
    ))
}
pub fn seal_snapshot(
    base: BaseSnapshot,
    state: Captured,
    records: Vec<Effect>,
    generation: u64,
) -> Snapshot {
    let base_sha = digest_json(&base);
    let records_sha = digest_json(&records);
    let mut snapshot = Snapshot {
        schema: SNAP_SCHEMA.into(),
        base,
        generation,
        state,
        records,
        tip: Tip {
            schema: TIP_SCHEMA.into(),
            base_sha256: base_sha.clone(),
            records_sha256: records_sha.clone(),
            contents_sha256: String::new(),
        },
    };
    snapshot.tip.contents_sha256 = contents_hash(&snapshot, &base_sha, &records_sha);
    snapshot
}
impl Snapshot {
    pub fn position(&self) -> Position {
        Position {
            head: self.state.info.head,
            events: self.state.info.events,
            records: self.records.len(),
        }
    }
    pub fn selection(&self) -> Selection {
        Selection {
            schema: WITNESS_SCHEMA.into(),
            store_id: self.state.info.store_id,
            base_sha256: self.tip.base_sha256.clone(),
            generation: self.generation,
            high_water_generation: self.generation,
            position: self.position(),
            contents_sha256: self.tip.contents_sha256.clone(),
        }
    }
}
pub fn validate_local(s: &Snapshot) -> Result<(), Refusal> {
    need(
        s.records.len() <= super::fixture::MAX_UNRESOLVED,
        "capacity",
    )?;
    need(
        s.schema == SNAP_SCHEMA && s.base.schema == BASE_SCHEMA && s.tip.schema == TIP_SCHEMA,
        "schema",
    )?;
    let id = s.state.info.store_id;
    need(
        s.base.cut.store_id == id && s.base.state.info.store_id == id,
        "store",
    )?;
    need(s.base.cut.sequence == s.base.state.info.head, "base")?;
    need(digest_json(&s.base) == s.tip.base_sha256, "base")?;
    need(digest_json(&s.records) == s.tip.records_sha256, "records")?;
    let mut last_ack: Option<u64> = None;
    for (i, effect) in s.records.iter().enumerate() {
        need(
            effect.index == i as u64 + 1 && effect.store_id == id,
            "records",
        )?;
        need(
            effect.outcome.is_some() != effect.acknowledged.is_some(),
            "records",
        )?;
        if let Some(outcome) = &effect.outcome {
            need(
                outcome.store_id == id && outcome.request_id == effect.request_id,
                "records",
            )?;
        }
        if let Some(ack) = effect.acknowledged {
            need(
                ack <= s.state.info.head && last_ack.is_none_or(|old| ack >= old),
                "records",
            )?;
            last_ack = Some(ack);
        }
    }
    match last_ack {
        Some(ack) => need(ack == s.state.consumer_acknowledged, "records")?,
        None => need(
            s.base.state.consumer_acknowledged == s.state.consumer_acknowledged,
            "records",
        )?,
    }
    need(
        contents_hash(s, &s.tip.base_sha256, &s.tip.records_sha256) == s.tip.contents_sha256,
        "contents",
    )?;
    Ok(())
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub schema: String,
    pub store_id: StoreId,
    pub base_sha256: String,
    pub generation: u64,
    pub high_water_generation: u64,
    pub position: Position,
    pub contents_sha256: String,
}
pub fn select(s: &Snapshot, w: &Selection) -> Result<(), Refusal> {
    validate_local(s)?;
    need(
        w.schema == WITNESS_SCHEMA && w.generation == w.high_water_generation,
        "authority",
    )?;
    need(w.store_id == s.state.info.store_id, "store")?;
    need(s.generation >= w.high_water_generation, "stale")?;
    need(s.generation <= w.high_water_generation, "future")?;
    need(w.base_sha256 == s.tip.base_sha256, "base")?;
    need(w.position == s.position(), "position")?;
    need(w.contents_sha256 == s.tip.contents_sha256, "contents")?;
    Ok(())
}
pub fn check_advance(previous: Option<&Selection>, next: &Selection) -> Result<(), Refusal> {
    need(
        next.schema == WITNESS_SCHEMA && next.generation == next.high_water_generation,
        "authority",
    )?;
    if let Some(prev) = previous {
        need(
            next.store_id == prev.store_id && next.generation > prev.high_water_generation,
            "not-advancing",
        )?;
    }
    Ok(())
}
