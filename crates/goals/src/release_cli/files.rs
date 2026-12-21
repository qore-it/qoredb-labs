use super::*;
use rustix::fs::OFlags;
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
};

pub(super) const REPORT_MAX: u64 = 4 << 20;
pub(super) const BINARY_MAX: u64 = 128 << 20;

pub(super) fn directory(path: &Path) -> Result<()> {
    require(
        fs::symlink_metadata(path)?.is_dir(),
        "expected real release directory",
    )
}

fn stamp(m: &Metadata) -> (u64, u64, u64, i64, i64) {
    (m.dev(), m.ino(), m.len(), m.ctime(), m.ctime_nsec())
}

pub(crate) fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let initial =
        fs::symlink_metadata(path).map_err(|e| invalid(format!("{}: {e}", path.display())))?;
    require(
        initial.is_file() && initial.len() > 0,
        "invalid release file type or size",
    )?;
    require(
        initial.len() <= limit,
        &format!("{} exceeds {limit} bytes", path.display()),
    )?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(path)?;
    let mut raw = Vec::new();
    (&file).take(limit + 1).read_to_end(&mut raw)?;
    require(
        raw.len() as u64 == initial.len()
            && stamp(&initial) == stamp(&file.metadata()?)
            && stamp(&initial) == stamp(&fs::symlink_metadata(path)?),
        "release file changed while reading",
    )?;
    Ok(raw)
}

pub(super) fn begin(root: &Path) -> Result<()> {
    fs::DirBuilder::new()
        .mode(0o700)
        .create(root)
        .map_err(|e| invalid(format!("--out requires a fresh directory: {e}")))?;
    Ok(())
}

pub(super) fn store(root: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(root.join(name))?;
    file.write_all(bytes)?;
    file.set_permissions(fs::Permissions::from_mode(mode(name)))?;
    file.sync_all()?;
    Ok(())
}

fn mode(name: &str) -> u32 {
    if name == "qoredb" { 0o500 } else { 0o400 }
}

pub(super) fn check_member(path: &Path, name: &str) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    require(
        meta.is_file() && meta.nlink() == 1 && meta.mode() & 0o7777 == mode(name),
        "invalid release member permissions or link",
    )
}

pub(super) fn finish(root: &Path) -> Result<()> {
    File::open(root)?.sync_all()?;
    let parent = root
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    File::open(parent)?.sync_all()?;
    Ok(())
}
