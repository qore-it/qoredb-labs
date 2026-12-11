use std::io;
use std::ops::Bound;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use redb::{BackendError, StorageBackend, backends::FileBackend};
use serde::Serialize;

#[derive(Debug, Default)]
pub(super) struct Meter {
    read_calls: AtomicU64,
    read_bytes: AtomicU64,
    write_calls: AtomicU64,
    write_bytes: AtomicU64,
    sync_calls: AtomicU64,
}

#[derive(Debug, Serialize)]
pub(super) struct Sample {
    pub read_calls: u64,
    pub read_bytes: u64,
    pub write_calls: u64,
    pub write_bytes: u64,
    pub sync_calls: u64,
}

impl Meter {
    pub fn sample(&self) -> Sample {
        Sample {
            read_calls: self.read_calls.load(Relaxed),
            read_bytes: self.read_bytes.load(Relaxed),
            write_calls: self.write_calls.load(Relaxed),
            write_bytes: self.write_bytes.load(Relaxed),
            sync_calls: self.sync_calls.load(Relaxed),
        }
    }
}

#[derive(Debug)]
pub(super) struct Metered {
    pub file: FileBackend,
    pub meter: Arc<Meter>,
}

impl StorageBackend for Metered {
    fn len(&self) -> io::Result<u64> {
        self.file.len()
    }

    fn read(&self, offset: u64, out: &mut [u8]) -> io::Result<()> {
        self.file.read(offset, out)?;
        self.meter.read_calls.fetch_add(1, Relaxed);
        self.meter.read_bytes.fetch_add(out.len() as u64, Relaxed);
        Ok(())
    }

    fn set_len(&self, len: u64) -> io::Result<()> {
        self.file.set_len(len)
    }

    fn sync_data(&self) -> io::Result<()> {
        self.file.sync_data()?;
        self.meter.sync_calls.fetch_add(1, Relaxed);
        Ok(())
    }

    fn write(&self, offset: u64, data: &[u8]) -> io::Result<()> {
        self.file.write(offset, data)?;
        self.meter.write_calls.fetch_add(1, Relaxed);
        self.meter.write_bytes.fetch_add(data.len() as u64, Relaxed);
        Ok(())
    }

    fn close(&self) -> io::Result<()> {
        self.file.close()
    }

    fn try_lock_range(&self, start: Bound<u64>, end: Bound<u64>) -> Result<bool, BackendError> {
        self.file.try_lock_range(start, end)
    }

    fn try_lock_shared_range(
        &self,
        start: Bound<u64>,
        end: Bound<u64>,
    ) -> Result<bool, BackendError> {
        self.file.try_lock_shared_range(start, end)
    }

    fn lock_range(&self, start: Bound<u64>, end: Bound<u64>) -> Result<(), BackendError> {
        self.file.lock_range(start, end)
    }

    fn lock_shared_range(&self, start: Bound<u64>, end: Bound<u64>) -> Result<(), BackendError> {
        self.file.lock_shared_range(start, end)
    }

    fn unlock_range(&self, start: Bound<u64>, end: Bound<u64>) -> Result<(), BackendError> {
        self.file.unlock_range(start, end)
    }

    fn query_lock_range(&self, start: Bound<u64>, end: Bound<u64>) -> Result<bool, BackendError> {
        self.file.query_lock_range(start, end)
    }
}
