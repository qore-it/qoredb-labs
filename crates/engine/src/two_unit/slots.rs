use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::FileExt;
use std::path::Path;

use rustix::fs::{AtFlags, Mode, OFlags, open, openat, unlinkat};
use rustix::io::Errno;

use super::packs::PackSeal;
use super::{Piece, Unit};
use crate::{Error, Result};

const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

pub(super) struct Slots([[File; 2]; 2]);

impl Slots {
    pub(super) fn create(root: &Path) -> Result<Self> {
        for unit in Unit::ALL {
            for relocated in [false, true] {
                fs::create_dir(root.join(unit.directory(relocated)))?;
            }
        }
        Self::open(root)
    }

    pub(super) fn open(root: &Path) -> Result<Self> {
        let dir = open(root, DIR_FLAGS, Mode::empty()).map_err(io::Error::from)?;
        let pair = |unit: Unit| -> Result<[File; 2]> {
            let get = |relocated| -> Result<File> {
                Ok(
                    openat(&dir, unit.directory(relocated), DIR_FLAGS, Mode::empty())
                        .map_err(io::Error::from)?
                        .into(),
                )
            };
            Ok([get(false)?, get(true)?])
        };
        Ok(Self([pair(Unit::Even)?, pair(Unit::Odd)?]))
    }

    fn directory(&self, unit: Unit, relocated: bool) -> &File {
        &self.0[unit.index()][usize::from(relocated)]
    }

    // Callers choose a slot which no committed locator has ever referenced in this generation.
    pub(super) fn stage(&self, seq: u64, unit: Unit, relocated: bool, bytes: &[u8]) -> Result<()> {
        self.stage_named(unit, relocated, &fragment_name(seq), bytes)
    }

    pub(super) fn stage_pack(
        &self,
        unit: Unit,
        relocated: bool,
        seal: PackSeal,
        bytes: &[u8],
    ) -> Result<()> {
        self.stage_named(unit, relocated, &seal.name(), bytes)
    }

    fn stage_named(&self, unit: Unit, relocated: bool, name: &str, bytes: &[u8]) -> Result<()> {
        let dir = self.directory(unit, relocated);
        let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC;
        let mode = Mode::RUSR | Mode::WUSR;
        let fresh = || openat(dir, name, flags, mode);
        let fd = match fresh() {
            Err(Errno::EXIST) => {
                unlinkat(dir, name, AtFlags::empty()).map_err(io::Error::from)?;
                fresh()
            }
            result => result,
        }
        .map_err(io::Error::from)?;
        let mut file = File::from(fd);
        file.write_all(bytes)?;
        {
            #[cfg(test)]
            let _span = crate::ack_trace::Span::new(crate::ack_trace::Phase::PayloadFileSync);
            file.sync_all()?;
        }
        {
            #[cfg(test)]
            let _span = crate::ack_trace::Span::new(crate::ack_trace::Phase::PayloadDirSync);
            dir.sync_all()?;
        }
        Ok(())
    }

    pub(super) fn read(&self, seq: u64, unit: Unit, piece: Piece) -> Result<Vec<u8>> {
        let (name, total, offset) = match piece.packed {
            None => (fragment_name(seq), piece.stored_bytes, 0),
            Some(pos) => {
                if !(pos.seal.first..=pos.seal.last).contains(&seq) {
                    return Err(Error::Corrupt("fragment sequence is outside its pack"));
                }
                (pos.seal.name(), pos.seal.bytes, pos.offset)
            }
        };
        self.read_named(
            unit,
            piece.relocated,
            &name,
            total,
            offset,
            piece.stored_bytes,
        )
    }

    pub(super) fn read_pack(&self, unit: Unit, relocated: bool, seal: PackSeal) -> Result<Vec<u8>> {
        self.read_named(unit, relocated, &seal.name(), seal.bytes, 0, seal.bytes)
    }

    fn read_named(
        &self,
        unit: Unit,
        relocated: bool,
        name: &str,
        total: usize,
        offset: usize,
        len: usize,
    ) -> Result<Vec<u8>> {
        if !offset.checked_add(len).is_some_and(|end| end <= total) {
            return Err(Error::Corrupt("read extends past published payload object"));
        }
        let dir = self.directory(unit, relocated);
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let fd = openat(dir, name, flags, Mode::empty()).map_err(|error| match error {
            Errno::NOENT | Errno::LOOP => {
                Error::Corrupt("published fragment is missing or not regular")
            }
            _ => Error::Storage(format!("cannot open published fragment: {error}")),
        })?;
        let file = File::from(fd);
        let meta = file
            .metadata()
            .map_err(|error| Error::Storage(format!("cannot stat published fragment: {error}")))?;
        if !meta.is_file() || meta.len() != total as u64 {
            return Err(Error::Corrupt(
                "published fragment type or size differs from locator",
            ));
        }
        let mut bytes = vec![0; len];
        file.read_exact_at(&mut bytes, offset as u64)
            .map_err(|error| {
                if error.kind() == io::ErrorKind::UnexpectedEof {
                    Error::Corrupt("short published fragment")
                } else {
                    Error::Storage(format!("cannot read published fragment: {error}"))
                }
            })?;
        Ok(bytes)
    }
}

pub(super) fn fragment_name(seq: u64) -> String {
    format!("{seq:020}.part")
}
