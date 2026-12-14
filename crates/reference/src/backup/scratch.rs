//! Private throwaway directories with cleanup on every error path.

use std::fs;
use std::path::{Path, PathBuf};

/// A directory this operation owns until it is explicitly kept or dropped.
pub(super) struct Cleanup {
    path: PathBuf,
    armed: bool,
}

impl Cleanup {
    /// Create a uniquely named private directory under `parent`.
    pub(super) fn create(parent: &Path, label: &str) -> crate::Result<Self> {
        let path = super::unique_dir(parent, label)?;
        Ok(Self { path, armed: true })
    }

    /// Create exactly `path`, which must not exist.
    pub(super) fn create_at(path: &Path, label: &str) -> crate::Result<Self> {
        super::layout::ensure_absent(path)?;
        super::io(fs::create_dir(path))?;
        let saved = Self {
            path: path.to_path_buf(),
            armed: true,
        };
        let parent = super::layout::parent_dir(path);
        if let Err(error) = super::layout::sync(parent) {
            return Err(format!("{label}: {error}"));
        }
        Ok(saved)
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    /// Keep the directory and hand back its path.
    pub(super) fn keep(mut self) -> PathBuf {
        self.armed = false;
        std::mem::take(&mut self.path)
    }
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}
