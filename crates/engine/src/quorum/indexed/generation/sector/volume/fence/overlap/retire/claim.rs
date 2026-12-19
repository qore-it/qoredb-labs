use super::*;
use mount::custody::Stamp;
use rustix::fs::{AtFlags, OFlags, unlinkat};
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    os::unix::fs::OpenOptionsExt,
};

struct Pinned {
    file: File,
    name: OsString,
    stamp: Stamp,
}

pub(super) struct Claim {
    pub volume: usize,
    pub role: usize,
    pub path: PathBuf,
    dir: File,
    files: Vec<Pinned>,
    pub pack: [u64; 2],
    pub bytes: u64,
}

fn open(path: &Path, flags: OFlags) -> Result<File> {
    let flags = flags | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    disk(
        OpenOptions::new()
            .read(true)
            .custom_flags(flags.bits() as i32)
            .open(path),
    )
}

impl Claim {
    pub fn capture(s: &Live, (volume, role): Target) -> Result<Self> {
        let path = s.selected.role(&s.binding.alarm.path, volume, role);
        let dir = open(&path, OFlags::DIRECTORY)?;
        let active = &s.binding.chain.volumes[volume];
        let holder = active
            .packs
            .iter()
            .find(|p| p.role == role)
            .ok_or(Failure::Unavailable)?;
        holder.check()?;
        let pack = holder.identity()?;
        let mut files = vec![];
        let mut bytes = 0u64;
        for p in selection::inspect(&path, role)? {
            let file = open(&p, OFlags::empty())?;
            let m = disk(file.metadata())?;
            if p.extension().is_some_and(|v| v == "pack") {
                require([m.dev(), m.ino()] == pack)?;
            }
            bytes = bytes.checked_add(m.len()).ok_or(Failure::Limit)?;
            let stamp = Stamp::of(Ok(m))?;
            stamp.matches(&file, &p)?;
            let name = p.file_name().ok_or(Failure::Invalid)?.to_owned();
            files.push(Pinned { file, name, stamp });
        }
        require(files.len() == if role < K { 3 } else { 1 })?;
        files.sort_by(|a, b| a.name.cmp(&b.name));
        let result = Self {
            volume,
            role,
            path,
            dir,
            files,
            pack,
            bytes,
        };
        result.validate()?;
        Ok(result)
    }

    pub fn count(&self) -> usize {
        self.files.len()
    }

    fn bound(&self) -> Result<()> {
        let fd = disk(self.dir.metadata())?;
        let m = disk(fs::symlink_metadata(&self.path))?;
        require(m.is_dir() && m.mode() & 0o022 == 0 && (m.dev(), m.ino()) == (fd.dev(), fd.ino()))
    }

    pub fn validate(&self) -> Result<()> {
        self.bound()?;
        require(selection::inspect(&self.path, self.role)?.len() == self.files.len())?;
        for f in &self.files {
            f.stamp.matches(&f.file, &self.path.join(&f.name))?;
        }
        Ok(())
    }

    pub fn unlink(&self, j: usize) -> Result<()> {
        self.bound()?;
        let f = &self.files[j];
        f.stamp.matches(&f.file, &self.path.join(&f.name))?;
        // The station excludes this slot until after directory sync.
        unlinkat(&self.dir, f.name.as_os_str(), AtFlags::empty()).map_err(|_| Failure::Unavailable)
    }

    pub fn sync(&self) -> Result<()> {
        self.bound()?;
        require(selection::inspect(&self.path, self.role)?.is_empty())?;
        disk(self.dir.sync_all())
    }
}
