use super::*;
use rustix::fs::{RenameFlags, renameat_with};
use std::os::unix::fs::DirBuilderExt;

#[derive(Debug, Serialize)]
pub struct CellBuild {
    pub lanes: usize,
    pub files: u64,
    pub source_bytes: u64,
    pub written_bytes: u64,
    pub readback_bytes: u64,
    pub seal_bytes: u64,
    pub slot_bytes: [[u64; 8]; 8],
    pub elapsed_us: u64,
}

impl Media {
    pub fn split_cells(&self, tier: &Tier, destination: &Path, lanes: usize) -> Result<CellBuild> {
        let started = Instant::now();
        let directory = self
            .directory
            .as_ref()
            .ok_or(Error::Invalid("cells need an indexed source"))?;
        if self.cells.is_some() || self.missing() != 0 {
            return Err(Error::Invalid("incomplete cell source"));
        }
        let seal = seal(&self.index, directory, lanes)?;
        let root = tier
            .0
            .files
            .root
            .get()
            .ok_or(Error::Invalid("unbound cell source"))?;
        let parent = destination
            .parent()
            .filter(|s| !s.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .canonicalize()?;
        let name = destination
            .file_name()
            .ok_or(Error::Invalid("invalid cell destination"))?;
        if parent.starts_with(root)
            || parent.starts_with(&tier.0.files.path)
            || !matches!(destination.symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
        {
            return Err(Error::Invalid("cell destination must be new and separate"));
        }
        let _lock = self.repair.lock().map_err(|_| Error::NeedsRecovery)?;
        let mut salt = [0; 16];
        File::open("/dev/urandom")?.read_exact(&mut salt)?;
        let temp = parent.join(format!(".qoredb-cells-{:032x}", u128::from_be_bytes(salt)));
        fs::DirBuilder::new().mode(0o700).create(&temp)?;
        let result = (|| {
            let mut paths = Vec::new();
            for slot in 0..8 {
                let base = temp.join(format!("slot-{slot}"));
                fs::create_dir(&base)?;
                for lane in 0..lanes {
                    let path = base.join(format!("lane-{lane}"));
                    fs::create_dir(&path)?;
                    paths.push(Tier::open(&path)?);
                }
            }
            let mut bill = CellBuild {
                lanes,
                files: 0,
                source_bytes: 0,
                written_bytes: 0,
                readback_bytes: 0,
                seal_bytes: seal.len() as u64,
                slot_bytes: [[0; 8]; 8],
                elapsed_us: 0,
            };
            let mut after = 0;
            for _ in 0..self.index.layout.extents {
                let certified = directory.certified(after)?;
                let row = certified.row;
                for (slot, hash) in certified.digests.iter().enumerate() {
                    let Some(hash) = hash else {
                        continue;
                    };
                    let member = self.member(slot)?;
                    let file = member.named_file(&row.name, row.lengths[slot])?;
                    let id = identity(&file)?;
                    let mut bytes = vec![0; row.lengths[slot]];
                    (&file).read_exact(&mut bytes).storage()?;
                    if Sha256::digest(&bytes).as_slice() != hash {
                        return Err(Error::Corrupt("invalid cell source bytes"));
                    }
                    member.unchanged(&row.name, Some(id))?;
                    bill.source_bytes += bytes.len() as u64;
                    for lane in 0..lanes {
                        let piece = part(&bytes, lane, lanes);
                        if piece.is_empty() {
                            continue;
                        }
                        let unit = &paths[slot * lanes + lane];
                        let loc = Locator::new(&piece);
                        let (created, stamp) = unit.stage_named(&row.name, loc, &piece)?;
                        if !created {
                            return Err(Error::Corrupt("duplicate cell stage"));
                        }
                        unit.unchanged(&row.name, Some(stamp))?;
                        bill.files += 1;
                        bill.slot_bytes[slot][lane] += piece.len() as u64;
                        bill.written_bytes += piece.len() as u64;
                        bill.readback_bytes += piece.len() as u64;
                    }
                }
                after = row.through;
            }
            if after != self.index.layout.through
                || bill.source_bytes != self.index.layout.coded_bytes
                || bill.written_bytes != bill.source_bytes
            {
                return Err(Error::Corrupt("incomplete cell coverage"));
            }
            for path in paths {
                path.sync_directory()?;
            }
            for slot in 0..8 {
                Tier::open(&temp.join(format!("slot-{slot}")))?.sync_directory()?;
            }
            let out = Tier::open(&temp)?;
            out.stage_named(SEAL, Locator::new(&seal), &seal)?;
            out.sync_directory()?;
            self.check()?;
            tier.check_binding()?;
            let fd = File::open(&parent)?;
            renameat_with(
                &fd,
                temp.file_name().expect("private stage"),
                &fd,
                name,
                RenameFlags::NOREPLACE,
            )
            .storage()?;
            fd.sync_all().storage()?;
            bill.elapsed_us = started.elapsed().as_micros() as u64;
            Ok(bill)
        })();
        if result.is_err() && temp.is_dir() {
            fs::remove_dir_all(temp)?;
        }
        result
    }
}
