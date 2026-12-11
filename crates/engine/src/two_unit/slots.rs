use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

use rustix::fs::{AtFlags, Mode, OFlags, open, openat, unlinkat};
use rustix::io::Errno;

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
        let dir = self.directory(unit, relocated);
        let name = fragment_name(seq);
        let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC;
        let mode = Mode::RUSR | Mode::WUSR;
        let fresh = || openat(dir, name.as_str(), flags, mode);
        let fd = match fresh() {
            Err(Errno::EXIST) => {
                unlinkat(dir, name.as_str(), AtFlags::empty()).map_err(io::Error::from)?;
                fresh()
            }
            result => result,
        }
        .map_err(io::Error::from)?;
        let mut file = File::from(fd);
        file.write_all(bytes)?;
        file.sync_all()?;
        dir.sync_all()?;
        Ok(())
    }

    pub(super) fn read(&self, seq: u64, unit: Unit, piece: Piece) -> Result<Vec<u8>> {
        let dir = self.directory(unit, piece.relocated);
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let fd =
            openat(dir, fragment_name(seq).as_str(), flags, Mode::empty()).map_err(|error| {
                match error {
                    Errno::NOENT | Errno::LOOP => {
                        Error::Corrupt("published fragment is missing or not regular")
                    }
                    _ => Error::Storage(format!("cannot open published fragment: {error}")),
                }
            })?;
        let mut file = File::from(fd);
        let meta = file
            .metadata()
            .map_err(|error| Error::Storage(format!("cannot stat published fragment: {error}")))?;
        if !meta.is_file() || meta.len() != piece.stored_bytes as u64 {
            return Err(Error::Corrupt(
                "published fragment type or size differs from locator",
            ));
        }
        let mut bytes = vec![0; piece.stored_bytes];
        file.read_exact(&mut bytes).map_err(|error| {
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
