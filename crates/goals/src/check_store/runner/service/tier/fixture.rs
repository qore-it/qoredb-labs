use super::super::{Host, Result, Run, ensure, history::History};
use crate::bench_server::{placement::Status, protocol::Partition};
use crate::check_store::{runner::support::path_string, tier as evidence};
use std::path::Path;

pub(super) struct Fixture {
    pub history: History,
    pub store: [u8; 16],
    pub root: String,
    pub dir: String,
    pub base: String,
    pub paused: String,
    pub paused_dir: String,
    pub portable_package: String,
    pub restored: String,
}

impl Fixture {
    pub(super) fn create(run: &mut Run<'_>) -> Result<Self> {
        let history = History::create(run, "tier", "qztier")?;
        let work = Path::new(&run.session.work);
        let mut f = Self {
            store: history.store,
            history,
            root: path_string(&work.join("tier"))?,
            dir: path_string(&work.join("tier-external"))?,
            base: path_string(&work.join("tier-base"))?,
            paused: path_string(&work.join("tier-paused"))?,
            paused_dir: path_string(&work.join("tier-paused-external"))?,
            portable_package: path_string(&work.join("tier-portable-package"))?,
            restored: path_string(&work.join("tier-restored"))?,
        };
        let policy = Partition {
            rows: evidence::ROWS,
            hot_rows: 0,
            interval_ms: 2,
        };
        let server = Host::partitioned(run, &f.root, f.store, &policy, "tier-seal.log")?;
        let mut peer = server.connect()?;
        for n in 1..=evidence::SEALED {
            f.history.commit(&mut peer, n)?;
        }
        let status = Status::wait(&mut peer, &policy, f.store, evidence::SEALED)?;
        ensure(
            status.partitions == evidence::SEALED_RANGES
                && status.hot_rows == 0
                && status.head == evidence::SEALED
                && status.batches == status.partitions,
            "sealing did not prepare the expected ranges",
        )?;
        server.finish(run)?;
        f.history.copies(run, &[&f.base, &f.paused])?;
        for root in [&f.base, &f.paused] {
            let local = super::status::durable(run, root, None)?;
            local.local()?;
            ensure(
                local.store_id == f.store
                    && local.head == status.head
                    && local.sealed_partitions == status.partitions
                    && local.sealed_through == status.through,
                "placement control differs from the sealed seed",
            )?;
        }
        std::fs::create_dir(&f.dir)?;
        std::fs::create_dir(&f.paused_dir)?;
        Ok(f)
    }
}
