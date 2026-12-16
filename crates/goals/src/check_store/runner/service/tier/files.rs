//! The external directory inventory and private copies used by the probes.
use super::super::{Result, ensure, invalid};
use crate::check_store::process::sha256_file;
use crate::check_store::runner::support::path_string;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub(super) struct Files {
    pub names: Vec<String>,
    pub bytes: u64,
}

impl Files {
    pub(super) fn count(&self) -> u64 {
        self.names.len() as u64
    }
}

/// Every entry must be one immutable range file named by its own SHA-256.
pub(super) fn inventory(dir: &Path) -> Result<Files> {
    let mut names = Vec::new();
    let mut bytes = 0u64;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| invalid("external file name is not UTF-8"))?;
        let meta = entry.path().symlink_metadata()?;
        ensure(
            meta.is_file() && meta.nlink() == 1 && meta.len() <= 9 * 1024 * 1024 && names.len() < 4,
            "external directory holds a non-file entry",
        )?;
        let stem = name
            .strip_suffix(".qpk")
            .filter(|stem| {
                stem.len() == 64 && stem.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            })
            .ok_or_else(|| invalid(&format!("external file {name} is not a 64-hex .qpk name")))?;
        let (digest, length) = sha256_file(&entry.path())?;
        ensure(
            digest == stem,
            &format!("external file {name} does not match its content digest"),
        )?;
        ensure(length > 0, "an external range file is empty")?;
        bytes = bytes
            .checked_add(length)
            .ok_or_else(|| invalid("external bytes overflow"))?;
        names.push(name);
    }
    names.sort();
    Ok(Files { names, bytes })
}

/// A fresh store copy plus a fresh copy of the whole external directory.
pub(in crate::check_store::runner::service) fn duplicate(
    work: &Path,
    root: &str,
    dir: &str,
    name: &str,
) -> Result<(String, String)> {
    let store = work.join(name);
    let external = PathBuf::from(format!("{}-external", store.display()));
    std::fs::create_dir(&store)?;
    std::fs::create_dir(&external)?;
    std::fs::copy(Path::new(root).join("store.qdb"), store.join("store.qdb"))?;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            std::fs::copy(entry.path(), external.join(entry.file_name()))?;
        }
    }
    Ok((path_string(&store)?, path_string(&external)?))
}

/// Flip one byte in the middle of a file; a digest check must reject it.
pub(super) fn corrupt(path: &Path) -> Result<()> {
    let mut bytes = std::fs::read(path)?;
    ensure(!bytes.is_empty(), "cannot corrupt an empty file")?;
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    std::fs::write(path, bytes)?;
    Ok(())
}

/// Flip every byte, so no selected positional slice can verify.
pub(super) fn damage(path: &Path) -> Result<()> {
    let mut bytes = std::fs::read(path)?;
    ensure(!bytes.is_empty(), "cannot damage an empty file")?;
    for byte in &mut bytes {
        *byte ^= 0xff;
    }
    std::fs::write(path, bytes)?;
    Ok(())
}
