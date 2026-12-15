//! The `tier` RPC and the durable projection printed by `status --tier`.
use super::super::{Peer, Result, Run, ensure, invalid};
use crate::bench_server::protocol::Tier;
pub(super) use crate::check_store::tier::{Durable, Status};
use serde_json::Value;
use std::time::{Duration, Instant};

pub(super) fn durable(run: &mut Run<'_>, root: &str, dir: Option<&str>) -> Result<Durable> {
    let mut args = vec!["status".into(), root.into(), "--tier".into()];
    if let Some(dir) = dir {
        args.push("--tier-dir".into());
        args.push(dir.into());
    }
    let value = run.cmd(args)?.0;
    serde_json::from_value(value)
        .map_err(|error| invalid(&format!("status --tier shape is wrong: {error}")))
}

/// The existing partition info must still be printed with a tier binding.
pub(super) fn partitions(run: &mut Run<'_>, root: &str, dir: &str) -> Result<Value> {
    let value = run
        .cmd(vec![
            "status".into(),
            root.into(),
            "--partitions".into(),
            "--tier-dir".into(),
            dir.into(),
        ])?
        .0;
    let object = value
        .as_object()
        .ok_or_else(|| invalid("partitions status is not an object"))?;
    let keys: Vec<&str> = {
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        keys
    };
    ensure(
        keys == [
            "directory_bytes",
            "head",
            "hot_rows",
            "packed_frame_bytes",
            "partitions",
            "store_id",
            "stored_frame_bytes",
            "through",
        ],
        "partitions status shape changed",
    )?;
    Ok(value)
}

impl Status {
    pub(super) fn read(peer: &mut Peer) -> Result<Self> {
        Self::parse(peer.tier()?)
    }

    pub(super) fn invariants(&self, store: [u8; 16], options: Option<Tier>) -> Result<()> {
        self.check()?;
        ensure(self.store_id == store, "tier status names another store")?;
        ensure(
            self.options == options,
            "tier options are not the requested ones",
        )
    }

    /// Poll for one exact prefix target, rejecting rewinds and overshoots.
    pub(super) fn wait(
        peer: &mut Peer,
        store: [u8; 16],
        options: Option<Tier>,
        target: u64,
    ) -> Result<Self> {
        let end = Instant::now() + Duration::from_secs(20);
        let mut last = 0;
        loop {
            let status = Status::read(peer)?;
            status.invariants(store, options)?;
            ensure(
                status.through >= last,
                "the externally routed prefix rewound",
            )?;
            last = status.through;
            if status.through == target {
                return Ok(status);
            }
            ensure(
                status.through < target,
                "external placement jumped past the expected boundary",
            )?;
            ensure(
                status.pending && Instant::now() < end,
                "external placement did not reach its target",
            )?;
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
