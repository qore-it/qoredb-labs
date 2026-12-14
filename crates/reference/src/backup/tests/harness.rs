//! Shared pilot scratch and exact-tree helpers for the package tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use sha2::{Digest as _, Sha256};

pub struct Pilot {
    path: PathBuf,
}

impl Pilot {
    pub fn new(label: &str) -> Self {
        let path = crate::backup::unique_dir(&std::env::temp_dir(), label).unwrap();
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Pilot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Relative path, length, content digest and modification time of one entry.
pub type Row = (String, u64, String, u128);

/// Exact digest of every file and directory below `root`.
pub fn tree(root: &Path) -> Vec<Row> {
    let mut rows = Vec::new();
    walk(root, root, &mut rows);
    rows.sort();
    rows
}

fn walk(base: &Path, dir: &Path, rows: &mut Vec<Row>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let relative = path
            .strip_prefix(base)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let meta = fs::symlink_metadata(&path).unwrap();
        let modified = meta
            .modified()
            .unwrap()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        if meta.is_dir() {
            rows.push((relative, 0, "directory".into(), modified));
            walk(base, &path, rows);
        } else {
            let bytes = fs::read(&path).unwrap();
            rows.push((relative, meta.len(), digest(&bytes), modified));
        }
    }
}

pub fn digest(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

pub fn digest_file(path: &Path) -> String {
    digest(&fs::read(path).unwrap())
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(char::from_digit(u32::from(byte >> 4), 16).unwrap());
        text.push(char::from_digit(u32::from(byte & 0x0f), 16).unwrap());
    }
    text
}
