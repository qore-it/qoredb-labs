//! Shared bindings and independent byte facts for the transient cache checks.
use super::super::super::status as tier_status;
use super::{Fixture, Host, Peer, Result, Run, ensure, fresh, history, status};
use crate::bench_server::{
    frame_inventory,
    placement::Status as SealedStatus,
    protocol::{Partition, StoreId, Tier},
};
use crate::check_store::{
    runner::support::path_string, tier_cache::Status as CacheStatus, tier_read::FAST_MS,
};
use serde_json::Value;
use std::path::Path;

pub(super) fn auto() -> Tier {
    Tier {
        interval_ms: FAST_MS,
        paused: false,
    }
}

pub(super) fn open(
    run: &Run<'_>,
    root: &str,
    id: [u8; 16],
    dir: &str,
    budget: Option<usize>,
    log: &str,
) -> Result<Host> {
    Host::tiered_cache(run, root, id, Path::new(dir), auto(), budget, log)
}

pub(super) fn cache(peer: &mut Peer, store: [u8; 16]) -> Result<CacheStatus> {
    let cache = CacheStatus::parse(peer.tier_cache()?)?;
    ensure(
        cache.store_id == store,
        "the transient cache names another store",
    )?;
    ensure(
        cache.mode == crate::bench_server::protocol::TIER_READ_AUTO,
        "the transient cache did not report auto",
    )?;
    Ok(cache)
}

pub(super) fn cold(cache: &CacheStatus) -> bool {
    cache.hits == 0
        && cache.misses == 0
        && cache.admissions == 0
        && cache.evictions == 0
        && cache.promotions == 0
        && cache.demotions == 0
        && cache.resident_ranges == 0
        && cache.resident_bytes == 0
        && cache.saved_bytes == 0
}

/// The whole immutable object length for the range holding `transaction`.
pub(super) fn range_bytes(f: &Fixture, transaction: u64) -> u64 {
    f.inventory.sizes[(transaction - 1) as usize].1
}

/// The stored frame length of `transaction`.
pub(super) fn frame_bytes(f: &Fixture, transaction: u64) -> u64 {
    f.inventory.sizes[(transaction - 1) as usize].0
}

pub(super) fn point(cut: &Value, key: &str) -> Value {
    status::point(cut, &format!("/tierread/{key}"))
}

pub(super) fn expect(peer: &mut Peer, f: &Fixture, probe: Value) -> Result<Value> {
    let expected = f.history.expected(&probe)?;
    let observed = peer.rpc(probe)?;
    ensure(
        observed == expected,
        "a cache-mode answer differs from replay",
    )?;
    Ok(observed)
}

/// One history and external directory whose single range holds one position.
pub(super) struct Tiny {
    pub history: history::History,
    pub store: [u8; 16],
    pub root: String,
    pub dir: String,
    pub frame_bytes: u64,
    pub object_bytes: u64,
}

pub(super) fn singleton(run: &mut Run<'_>) -> Result<Tiny> {
    let mut history = history::History::create(run, "tiercache1", "qztiercache1")?;
    let work = Path::new(&run.session.work);
    let root = path_string(&work.join("tiercache1"))?;
    let dir = path_string(&work.join("tiercache1-external"))?;
    let store = history.store;
    let seal = Partition {
        rows: 1,
        hot_rows: 0,
        interval_ms: 2,
    };
    let server = Host::partitioned(run, &root, store, &seal, "cache1-seal.log")?;
    let mut peer = server.connect()?;
    history.commit(&mut peer, 1)?;
    let sealed = SealedStatus::wait(&mut peer, &seal, store, 1)?;
    ensure(
        sealed.partitions == 1 && sealed.head == 1 && !sealed.pending,
        "the singleton history did not seal one position",
    )?;
    server.finish(run)?;

    std::fs::create_dir(&dir)?;
    let policy = auto();
    let server = Host::tiered(
        run,
        &root,
        store,
        Path::new(&dir),
        &policy,
        "cache1-route.log",
    )?;
    let mut peer = server.connect()?;
    let routed = tier_status::Status::wait(&mut peer, store, Some(policy), 1)?;
    ensure(
        routed.through == 1 && routed.partitions == 1 && !routed.pending,
        "the singleton range was not routed externally",
    )?;
    server.finish(run)?;
    let inventory = frame_inventory::inspect(Path::new(&dir), StoreId(store), 1)?;
    ensure(
        inventory.ranges == 1
            && inventory.transactions == 1
            && inventory.sizes.len() == 1
            && inventory.sizes[0].1 > inventory.sizes[0].0,
        "the singleton range inventory is wrong",
    )?;
    Ok(Tiny {
        history,
        store,
        root,
        dir,
        frame_bytes: inventory.frame_bytes,
        object_bytes: inventory.object_bytes,
    })
}

pub(super) fn proof_free(run: &Run<'_>, f: &Fixture, tag: &str) -> Result<(String, String)> {
    fresh(run, &f.root, &f.dir, tag)
}

pub(super) struct Facts {
    pub hits: super::miss_hit::Hits,
    pub eviction: super::eviction::Eviction,
    pub limits: super::limits::Limits,
    pub isolation: super::isolation::Isolation,
    pub restart: super::restart::Restart,
}
