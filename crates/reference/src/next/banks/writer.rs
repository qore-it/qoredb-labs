//! A partial write is never a partial proof. Verify the full frame after
//! forcing its extent, with at most one corrective pass for stale gaps.
use super::{Blob, Disk, Error, File, FileExt, History, Result, boundary, darn, digest, offset};
use crate::next::{BankWrite, Work};
use std::ops::Range;

struct Change<'a> {
    pin: &'a Blob,
    frame: &'a [u8],
    regions: Vec<Range<usize>>,
}

impl Change<'_> {
    fn write(&self, file: &File, work: &mut Work, repair: bool) -> Result<()> {
        for range in &self.regions {
            let data = &self.frame[range.clone()];
            let start = offset(self.pin.id) + range.start as u64;
            #[cfg(test)]
            {
                let stop = if repair { "torn-repair" } else { "torn-bank" };
                if super::super::crash::stopping(stop) {
                    file.write_all_at(&data[..data.len().div_ceil(2)], start)?;
                    boundary(stop);
                }
            }
            file.write_all_at(data, start)?;
            #[cfg(test)]
            if super::super::crash::stopping(if repair {
                "failed-repair"
            } else {
                "failed-span"
            }) {
                file.write_all_at(&[data[0] ^ 1], start)?;
            }
            work.span(range.start as u64, data.len() as u64);
            if repair {
                work.index_repair_bytes += data.len() as u64;
            }
            boundary(if repair {
                "repair-written"
            } else {
                "index-span"
            });
        }
        Ok(())
    }

    fn check(&self, file: &File, work: &mut Work, can_repair: bool) -> Result<Vec<Range<usize>>> {
        let mut actual = vec![0; self.frame.len()];
        file.read_exact_at(&mut actual, offset(self.pin.id))?;
        work.verified(self.pin.bytes);
        if actual == self.frame && digest(&actual) == self.pin.digest {
            return Ok(vec![]);
        }
        if !can_repair
            || actual == self.frame
            || self
                .regions
                .iter()
                .any(|r| actual[r.clone()] != self.frame[r.clone()])
        {
            return Err(Error::Corrupt("index bank readback"));
        }
        // Only skipped regions differed. Reconstruct them from the
        // original candidate, never from the unselected bytes.
        Ok(darn::compared(&actual, self.frame))
    }
}

pub(super) fn install(
    file: &File,
    group: Vec<(&Blob, &[u8])>,
    disk: &mut Disk,
    base: u64,
    history: &History,
) -> Result<()> {
    let work = &mut disk.work;
    let mut pages = Vec::with_capacity(group.len());
    for (pin, frame) in group {
        let replacing = pin.id / 2 < base;
        let regions = match (replacing, disk.strategy) {
            (true, BankWrite::Darn) => history.predict(pin.id, frame)?,
            (true, BankWrite::Compare) => {
                let mut current = vec![0; frame.len()];
                file.read_exact_at(&mut current, offset(pin.id))?;
                work.probe(pin.bytes);
                darn::compared(&current, frame)
            }
            _ => std::iter::once(0..frame.len()).collect(),
        };
        let page = Change {
            pin,
            frame,
            regions,
        };
        let before = work.index_write_bytes;
        page.write(file, work, false)?;
        work.index_frame_bytes += pin.bytes;
        work.index_partial_pages += u64::from(work.index_write_bytes - before < pin.bytes);
        work.index_writes += 1;
        work.index_reused += u64::from(replacing);
        pages.push(page);
        boundary("bank-written");
    }
    boundary("before-index-sync");
    file.sync_all()?;
    work.index_syncs += 1;
    boundary("after-index-sync");
    let mut repair = vec![];
    for mut page in pages {
        let gaps = page.check(file, work, disk.strategy == BankWrite::Darn)?;
        if !gaps.is_empty() {
            page.regions = gaps;
            repair.push(page);
        }
    }
    if !repair.is_empty() {
        boundary("repair-planned");
        for page in &repair {
            page.write(file, work, true)?;
            work.index_repair_pages += 1;
        }
        file.sync_all()?;
        work.index_syncs += 1;
        work.index_repair_syncs += 1;
        boundary("repair-synced");
        for page in repair {
            page.check(file, work, false)?;
        }
        boundary("repair-checked");
    }
    Ok(())
}
