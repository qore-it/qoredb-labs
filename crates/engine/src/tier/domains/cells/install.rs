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

pub(crate) struct Stage<'a> {
    paths: &'a [Tier],
    bill: &'a mut CellBuild,
}

impl Stage<'_> {
    fn append(&mut self, name: &str, slot: usize, pieces: Vec<Vec<u8>>) -> Result<()> {
        for (lane, piece) in pieces.into_iter().enumerate() {
            if piece.is_empty() {
                continue;
            }
            let unit = &self.paths[slot * self.bill.lanes + lane];
            let (created, stamp) = unit.stage_named(name, Locator::new(&piece), &piece)?;
            if !created {
                return Err(Error::Corrupt("duplicate cell stage"));
            }
            unit.unchanged(name, Some(stamp))?;
            self.bill.files += 1;
            self.bill.slot_bytes[slot][lane] += piece.len() as u64;
            self.bill.written_bytes += piece.len() as u64;
            self.bill.readback_bytes += piece.len() as u64;
        }
        Ok(())
    }

    fn source(
        &mut self,
        member: &Tier,
        name: &str,
        len: usize,
        hash: &[u8; 32],
    ) -> Result<Vec<u8>> {
        let file = member.named_file(name, len)?;
        let id = identity(&file)?;
        let mut bytes = vec![0; len];
        (&file).read_exact(&mut bytes).storage()?;
        if Sha256::digest(&bytes).as_slice() != hash {
            return Err(Error::Corrupt("invalid cell source bytes"));
        }
        member.unchanged(name, Some(id))?;
        self.bill.source_bytes += len as u64;
        Ok(bytes)
    }

    pub fn pack(&mut self, media: &Media, bundle: &Bundle, mode: PackMode) -> Result<()> {
        let unit = &bundle.unit;
        for (slot, segments) in bundle.segments.iter().enumerate() {
            let mut body = Vec::with_capacity(unit.lengths[slot]);
            for segment in segments {
                if body.len() != segment.span.start {
                    return Err(Error::Corrupt("packed source gap"));
                }
                body.extend(self.source(
                    media.member(slot)?,
                    &segment.name,
                    segment.span.len(),
                    &segment.digest,
                )?);
            }
            if body.len() != unit.lengths[slot] {
                return Err(Error::Corrupt("packed source length mismatch"));
            }
            let pieces = span::encode(unit, slot, &body, self.bill.lanes, Some(mode))?;
            self.append(&unit.name, slot, pieces)?;
        }
        Ok(())
    }
}

impl Media {
    pub fn split_cells(&self, tier: &Tier, destination: &Path, lanes: usize) -> Result<CellBuild> {
        self.stage_cells(tier, destination, lanes, None, |stage, directory| {
            let mut after = 0;
            for _ in 0..self.index.layout.extents {
                let certified = directory.certified(after)?;
                let row = certified.row;
                for (slot, hash) in certified.digests.iter().enumerate() {
                    let Some(hash) = hash else {
                        continue;
                    };
                    let bytes =
                        stage.source(self.member(slot)?, &row.name, row.lengths[slot], hash)?;
                    stage.append(
                        &row.name,
                        slot,
                        (0..lanes).map(|l| part(&bytes, l, lanes)).collect(),
                    )?;
                }
                after = row.through;
            }
            Ok(after)
        })
    }

    pub fn stage_cells(
        &self,
        tier: &Tier,
        destination: &Path,
        lanes: usize,
        book: Option<&Book>,
        fill: impl FnOnce(&mut Stage<'_>, &directory::Directory) -> Result<u64>,
    ) -> Result<CellBuild> {
        let started = Instant::now();
        let directory = self
            .directory
            .as_ref()
            .ok_or(Error::Invalid("cells need an indexed source"))?;
        if self.cells.is_some() || self.missing() != 0 {
            return Err(Error::Invalid("incomplete cell source"));
        }
        let seal = seal(&self.index, directory, lanes, book)?;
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
            let after = fill(
                &mut Stage {
                    paths: &paths,
                    bill: &mut bill,
                },
                directory,
            )?;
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
