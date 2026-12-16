use super::*;

#[derive(Default)]
pub(super) struct Counts {
    pub transfers: u64,
    pub max_transfer_ranges: u64,
    pub max_transfer_bytes: u64,
    pub batch: usize,
    pub lanes: usize,
    pub turns: u64,
    pub units: u64,
    pub max_batch_units: u64,
    pub max_live_lanes: u64,
    pub max_batch_bytes: u64,
    pub scrub_us: u64,
    pub max_scrub_us: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CodeWorkerStatus {
    pub store_id: StoreId,
    pub head: u64,
    pub transfers: u64,
    pub max_transfer_ranges: u64,
    pub max_transfer_bytes: u64,
    pub scrub_batch: u64,
    pub scrub_lanes: u64,
    pub turns: u64,
    pub units: u64,
    pub max_batch_units: u64,
    pub max_live_lanes: u64,
    pub max_batch_bytes: u64,
    pub scrub_us: u64,
    pub max_scrub_us: u64,
}

impl Maintenance {
    pub(crate) fn code_workers(&self, store: &Store) -> Result<CodeWorkerStatus> {
        let info = store.info()?;
        let work = self.counters();
        let w = &work.workers;
        Ok(CodeWorkerStatus {
            store_id: info.store_id,
            head: info.head,
            transfers: w.transfers,
            max_transfer_ranges: w.max_transfer_ranges,
            max_transfer_bytes: w.max_transfer_bytes,
            scrub_batch: w.batch as u64,
            scrub_lanes: w.lanes as u64,
            turns: w.turns,
            units: w.units,
            max_batch_units: w.max_batch_units,
            max_live_lanes: w.max_live_lanes,
            max_batch_bytes: w.max_batch_bytes,
            scrub_us: w.scrub_us,
            max_scrub_us: w.max_scrub_us,
        })
    }
}
