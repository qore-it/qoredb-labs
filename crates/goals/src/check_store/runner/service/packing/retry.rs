//! Exact retries against the anchored copy: the same acknowledgement, the same
//! head, the same stored bytes and no second packing batch.
use super::super::{Result, Run, ensure};
use super::fixture::{self, Fixture};
use super::temporal::Temporal;
use crate::bench_server::protocol::FRAME_PACKING_TEMPORAL;
use crate::check_store::packing as evidence;
use serde_json::json;

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, temporal: &Temporal) -> Result<()> {
    let server = fixture::host(
        run,
        &f.temporal,
        f.store,
        Some(&f.temporal_dir),
        FRAME_PACKING_TEMPORAL,
        None,
        "packing-retry.log",
    )?;
    let mut peer = server.connect()?;
    let before = fixture::status(&mut peer, f.store)?;
    ensure(
        before.mode == FRAME_PACKING_TEMPORAL
            && before.packed_layout
            && before.through == evidence::HEAD
            && before.batches == 0
            && before.transactions == 0
            && before.temporal == 0
            && before.anchor_bytes == 0,
        "the reopened anchored binding did not start with clean counters",
    )?;
    let (head, stored) = fixture::frames(&mut peer)?;
    ensure(
        head == evidence::HEAD && stored == temporal.stored,
        "the reopened anchored store lost its head or stored bytes",
    )?;
    for (index, request) in f.requests.iter().enumerate() {
        ensure(
            peer.rpc(json!({"op":"commit","request":request}))? == f.receipts[index],
            "a retried request changed its acknowledgement",
        )?;
    }
    let after = fixture::status(&mut peer, f.store)?;
    let (head, stored) = fixture::frames(&mut peer)?;
    ensure(
        after == before && head == evidence::HEAD && stored == temporal.stored,
        "retries repacked, duplicated or rewrote the sealed history",
    )?;
    temporal
        .answers
        .compare(&mut peer, "the retried anchored copy")?;
    server.finish(run)
}
