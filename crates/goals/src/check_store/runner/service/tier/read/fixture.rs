use super::super::super::{Host, Result, Run, ensure, history::History};
use crate::bench_server::{
    frame_inventory,
    placement::Status as SealedStatus,
    protocol::{Partition, StoreId, Tier},
};
use crate::check_store::{
    runner::support::path_string,
    tier as evidence,
    tier_read::{FAST_MS, SEED_THROUGH},
};
use std::path::Path;

pub(super) struct Fixture {
    pub history: History,
    pub store: [u8; 16],
    pub root: String,
    pub dir: String,
    pub base: String,
    pub inventory: frame_inventory::Inventory,
}

impl Fixture {
    pub(super) fn create(run: &mut Run<'_>) -> Result<Self> {
        let history = History::create(run, "tierread", "qztierread")?;
        let work = Path::new(&run.session.work);
        let mut history = history;
        let root = path_string(&work.join("tierread"))?;
        let dir = path_string(&work.join("tierread-external"))?;
        let base = path_string(&work.join("tierread-base"))?;
        let store = history.store;
        let seal = Partition {
            rows: evidence::ROWS,
            hot_rows: 0,
            interval_ms: 2,
        };
        let server = Host::partitioned(run, &root, store, &seal, "read-seal.log")?;
        let mut peer = server.connect()?;
        for n in 1..=evidence::SEALED {
            history.commit(&mut peer, n)?;
        }
        let sealed = SealedStatus::wait(&mut peer, &seal, store, evidence::SEALED)?;
        ensure(
            sealed.partitions == evidence::SEALED_RANGES
                && sealed.hot_rows == 0
                && sealed.head == evidence::SEALED,
            "sealing did not prepare the expected frame ranges",
        )?;
        server.finish(run)?;
        history.copies(run, &[&base])?;

        // Route the sealed prefix with the whole control: external files, no proofs.
        std::fs::create_dir(&dir)?;
        let policy = Tier {
            interval_ms: FAST_MS,
            paused: false,
        };
        let server = Host::tiered(
            run,
            &root,
            store,
            Path::new(&dir),
            &policy,
            "read-route.log",
        )?;
        let mut peer = server.connect()?;
        let routed =
            super::super::status::Status::wait(&mut peer, store, Some(policy), evidence::SEALED)?;
        ensure(
            routed.through == SEED_THROUGH
                && routed.partitions == evidence::SEALED_RANGES
                && routed.moved_transactions == evidence::SEALED
                && !routed.pending,
            "the whole control did not route the sealed prefix",
        )?;
        server.finish(run)?;
        let inventory =
            frame_inventory::inspect(Path::new(&dir), StoreId(store), evidence::SEALED as usize)?;
        ensure(
            inventory.transactions == evidence::SEALED
                && inventory.ranges == evidence::SEALED_RANGES
                && inventory.frame_bytes == routed.frame_bytes
                && inventory.object_bytes == routed.file_bytes
                && inventory
                    .objects
                    .iter()
                    .enumerate()
                    .all(|(i, (_, end))| *end == ((i + 1) * evidence::ROWS) as u64),
            "routed objects differ from the generated seed",
        )?;
        Ok(Self {
            store,
            history,
            root,
            dir,
            base,
            inventory,
        })
    }
}

/// A private copy of the routed seed (store file plus every external object).
pub(super) fn fresh(run: &Run<'_>, root: &str, dir: &str, name: &str) -> Result<(String, String)> {
    super::super::files::duplicate(Path::new(&run.session.work), root, dir, name)
}
