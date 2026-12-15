//! The flat `tier_reads` RPC and the durable `status --frame-index` projection.
use super::super::super::{Peer, Result, Run, ensure, invalid};
use crate::bench_server::protocol::TIER_READ_FRAME;
pub(super) use crate::check_store::tier_read::{Durable, Status};
use serde_json::Value;
use std::time::{Duration, Instant};

impl Status {
    pub(super) fn read(peer: &mut Peer) -> Result<Self> {
        Self::parse(peer.tier_reads()?)
    }

    pub(super) fn bound(&self, store: [u8; 16], mode: &str) -> Result<()> {
        self.check()?;
        ensure(self.store_id == store, "frame status names another store")?;
        ensure(self.mode == mode, "frame status reports another read mode")
    }
}

/// Poll for one exact verified prefix, rejecting rewinds and overshoots.
pub(super) struct Waited {
    pub status: Status,
    pub lag: u64,
}

pub(super) fn wait(
    peer: &mut Peer,
    store: [u8; 16],
    mode: &str,
    target_through: u64,
    target_external: u64,
) -> Result<Waited> {
    let end = Instant::now() + Duration::from_secs(20);
    let mut last = 0;
    let mut lag = 0;
    loop {
        let status = Status::read(peer)?;
        status.bound(store, mode)?;
        ensure(status.through >= last, "the verified prefix rewound")?;
        if status.external_through > crate::check_store::tier_read::SEED_THROUGH
            && status.through < status.external_through
        {
            // A published range without its proof would break atomic coverage.
            lag += 1;
        }
        ensure(
            status.through <= target_through && status.external_through <= target_external,
            "frame coverage jumped past the expected boundary",
        )?;
        last = status.through;
        if status.through == target_through && status.external_through == target_external {
            return Ok(Waited { status, lag });
        }
        ensure(
            Instant::now() < end,
            "frame coverage did not reach its target",
        )?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Poll until the first proof object appears, then return that exact state.
pub(super) fn first_object(peer: &mut Peer, store: [u8; 16]) -> Result<Status> {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let status = Status::read(peer)?;
        status.bound(store, TIER_READ_FRAME)?;
        if status.through > 0 {
            return Ok(status);
        }
        ensure(
            status.pending && Instant::now() < end,
            "no proof object was built on an eligible prefix",
        )?;
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// `status ROOT --frame-index --tier-dir DIR` prints exactly the seven durable fields.
pub(super) fn durable(run: &mut Run<'_>, root: &str, dir: &str) -> Result<Durable> {
    let value = run
        .cmd(vec![
            "status".into(),
            root.into(),
            "--frame-index".into(),
            "--tier-dir".into(),
            dir.into(),
        ])?
        .0;
    if value.as_object().is_some_and(|object| object.len() != 7) {
        return Err(invalid("frame-index status is not 7 fields"));
    }
    serde_json::from_value(value)
        .map_err(|error| invalid(&format!("frame-index status shape is wrong: {error}")))
}

/// `tier_reads` whole plus frame counters must equal the existing tier object counters.
pub(super) fn accounting(peer: &mut Peer) -> Result<()> {
    let tier = super::super::status::Status::parse(peer.tier()?)?;
    let reads = Status::read(peer)?;
    ensure(
        Some(tier.object_reads) == reads.whole_reads.checked_add(reads.frame_reads),
        "tier object_reads do not count whole and frame reads",
    )?;
    ensure(
        Some(tier.object_read_bytes) == reads.whole_bytes.checked_add(reads.frame_bytes),
        "tier object_read_bytes do not count whole and frame bytes",
    )?;
    Ok(())
}

/// A point probe and its independently replayed answer.
pub(super) fn point(cut: &Value, entity: &str) -> Value {
    serde_json::json!({"op":"point","cut":cut,"entity":entity,"selector":"latest"})
}

pub(super) fn feed(cut: &Value, after: u64) -> Value {
    serde_json::json!({"op":"feed","cut":cut,"after":after,
        "limits":{"rows":8,"bytes":8*1024*1024,"examined":256}})
}

/// One page reply without its observed cost fields, for replay comparison.
pub(super) fn page(peer: &mut Peer, probe: Value) -> Result<Value> {
    let mut observed = peer.rpc(probe)?;
    let object = observed
        .as_object_mut()
        .ok_or_else(|| invalid("feed reply is not an object"))?;
    for field in ["examined", "decoded_bytes"] {
        if !object.remove(field).is_some_and(|value| value.is_u64()) {
            return Err(invalid("feed reply has no observed cost"));
        }
    }
    Ok(observed)
}
