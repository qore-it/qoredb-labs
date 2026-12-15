//! The first eligible batch, and live writes while the next batch is parked.
use super::super::{Host, Peer, Result, Run, ensure};
use super::fixture::Fixture;
use super::status::Status;
use crate::bench_server::protocol::Tier;
use crate::check_store::tier as evidence;
use serde_json::json;
use std::path::Path;

pub(super) struct Live {
    pub host: Host,
    pub peer: Peer,
    pub parked: Status,
}

fn policy(interval_ms: u64) -> Tier {
    Tier {
        interval_ms,
        paused: false,
    }
}

pub(super) fn threshold(run: &mut Run<'_>, f: &Fixture) -> Result<Live> {
    let tier = policy(evidence::PARKED_MS);
    let host = Host::tiered(
        run,
        &f.root,
        f.store,
        Path::new(&f.dir),
        &tier,
        "tier-threshold.log",
    )?;
    ensure(
        host.ready().tier == Some(tier),
        "readiness did not echo the requested tier options",
    )?;
    let mut peer = host.connect()?;
    let first = Status::wait(&mut peer, f.store, Some(tier), evidence::FIRST)?;
    ensure(
        first.sealed_through == evidence::SEALED
            && first.sealed_partitions == evidence::SEALED_RANGES
            && first.partitions == 1
            && first.moves == 1
            && first.moved_transactions == evidence::FIRST
            && first.pending
            && first.frame_bytes > 0
            && first.directory_bytes == 80 + 4 * evidence::FIRST
            && first.file_bytes == first.frame_bytes + first.directory_bytes
            && first.locator_bytes == evidence::LOCATOR_BYTES
            && first.written_bytes == first.file_bytes
            && first.reused_bytes == 0,
        "the first eligible batch did not move exactly the oldest range",
    )?;
    let files = super::files::inventory(Path::new(&f.dir))?;
    ensure(
        files.count() == 1 && files.bytes == first.file_bytes,
        "the first batch did not publish exactly one immutable file",
    )?;
    Ok(Live {
        host,
        peer,
        parked: first,
    })
}

fn probes(f: &Fixture, head: u64) -> Vec<serde_json::Value> {
    let mut probes = Vec::new();
    for cut in [0, evidence::FIRST, 6, 9, evidence::SEALED, head] {
        probes.push(json!({
            "op": "point",
            "cut": f.history.view.cut(cut),
            "entity": "/tier/a",
            "selector": "latest",
        }));
        probes.push(json!({
            "op": "feed",
            "cut": f.history.view.cut(cut),
            "after": cut.saturating_sub(2),
            "limits": {"rows": 8, "bytes": 8 * 1024 * 1024, "examined": 256},
        }));
    }
    probes
}

/// The parked batch must not move while acknowledged writes are served.
pub(super) fn movement(f: &mut Fixture, live: Live) -> Result<Live> {
    let Live {
        host,
        mut peer,
        parked,
    } = live;
    let tier = policy(evidence::PARKED_MS);
    for n in evidence::SEALED + 1..=evidence::PARKED_HEAD {
        f.history.commit(&mut peer, n)?;
        let status = Status::read(&mut peer)?;
        status.invariants(f.store, Some(tier))?;
        ensure(
            status.head == n
                && status.through == evidence::FIRST
                && status.partitions == 1
                && status.moves == 1
                && status.pending,
            "a write changed the parked external prefix",
        )?;
    }
    for (index, probe) in probes(f, evidence::PARKED_HEAD).iter().enumerate() {
        let mut observed = peer.rpc(probe.clone())?;
        if probe["op"] != "point" {
            let page = observed
                .as_object_mut()
                .ok_or_else(|| qoredb_goals::GoalError::Invalid("invalid page".into()))?;
            for field in ["examined", "decoded_bytes"] {
                ensure(
                    page.remove(field).is_some_and(|v| v.is_u64()),
                    "missing probe cost",
                )?;
            }
        }
        ensure(
            observed == f.history.expected(probe)?,
            &format!("live placement answer {index} differs from replay"),
        )?;
    }
    let parked_now = Status::read(&mut peer)?;
    ensure(
        parked_now.head == evidence::PARKED_HEAD
            && parked_now.through == parked.through
            && parked_now.moved_transactions == parked.moved_transactions
            && parked_now.object_reads == 2
            && parked_now.file_bytes.checked_mul(2) == Some(parked_now.object_read_bytes)
            && parked_now.pending
            && parked_now.frame_bytes == parked.frame_bytes,
        "live writes rewrote the parked external prefix",
    )?;
    Ok(Live {
        host,
        peer,
        parked: parked_now,
    })
}
