//! Fresh tool-owned scratch and identity-checked cleanup.
//!
//! Every cell root is created by the engine under a workspace allocated by this
//! invocation. Roots are removed after their cell is measured, only while the
//! directory identity and the sole `store.qdb` authority identity are unchanged.
//! Evidence files are removed only while their file identity is unchanged.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::Result;

pub const AUTHORITY_FILE: &str = "store.qdb";

#[derive(Clone)]
pub struct OwnedRoot {
    path: PathBuf,
    label: String,
    dev: u64,
    ino: u64,
    authority_dev: u64,
    authority_ino: u64,
}

struct OwnedFile {
    path: PathBuf,
    dev: u64,
    ino: u64,
}

pub struct Workspace {
    path: PathBuf,
    dev: u64,
    ino: u64,
    roots: Vec<OwnedRoot>,
    files: Vec<OwnedFile>,
}

#[derive(Debug)]
pub struct CleanupReport {
    pub removed_roots: usize,
    pub removed_files: usize,
    pub workspace_removed: bool,
    pub preserved: Vec<String>,
    pub refused: Option<String>,
}

/// Refuses a cell root that already exists; the engine must create it.
pub fn ensure_fresh_root(root: &Path) -> Result<()> {
    match fs::symlink_metadata(root) {
        Ok(_) => Err(format!(
            "refusing existing cell root {}; each cell creates a fresh store",
            root.display()
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot stat cell root {}: {error}", root.display())),
    }
}

impl Workspace {
    pub fn create(base: &Path, label: &str) -> Result<Self> {
        let base_meta = fs::symlink_metadata(base)
            .map_err(|error| format!("workspace base {}: {error}", base.display()))?;
        if !base_meta.file_type().is_dir() {
            return Err(format!(
                "workspace base {} is not a directory",
                base.display()
            ));
        }
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| format!("clock: {error}"))?
            .as_nanos();
        for attempt in 0..32u32 {
            let name = format!(
                "qoredb-audit-study-{}-{nanos}-{attempt}-{label}",
                std::process::id()
            );
            let path = base.join(name);
            match fs::create_dir(&path) {
                Ok(()) => {
                    let meta = fs::symlink_metadata(&path)
                        .map_err(|error| format!("capture workspace: {error}"))?;
                    if !meta.file_type().is_dir() {
                        return Err("workspace was not created as a directory".into());
                    }
                    return Ok(Self {
                        path,
                        dev: meta.dev(),
                        ino: meta.ino(),
                        roots: Vec::new(),
                        files: Vec::new(),
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(format!(
                        "cannot create workspace under {}: {error}",
                        base.display()
                    ));
                }
            }
        }
        Err("could not allocate a unique workspace directory".into())
    }

    pub fn root_path(&self, repeat: u32, cell: &str) -> PathBuf {
        self.path.join(format!("repeat-{repeat}-{cell}"))
    }

    pub fn register_root(&mut self, root: &Path, label: &str) -> Result<()> {
        let root_meta = fs::symlink_metadata(root)
            .map_err(|error| format!("capture root {}: {error}", root.display()))?;
        if !root_meta.file_type().is_dir() {
            return Err(format!("root {} is not a directory", root.display()));
        }
        let authority = root.join(AUTHORITY_FILE);
        let authority_meta = fs::symlink_metadata(&authority)
            .map_err(|error| format!("capture authority {}: {error}", authority.display()))?;
        if !authority_meta.file_type().is_file() {
            return Err(format!(
                "authority {} is not a regular file",
                authority.display()
            ));
        }
        self.roots.push(OwnedRoot {
            path: root.to_path_buf(),
            label: label.to_string(),
            dev: root_meta.dev(),
            ino: root_meta.ino(),
            authority_dev: authority_meta.dev(),
            authority_ino: authority_meta.ino(),
        });
        Ok(())
    }

    pub fn create_evidence(&mut self, name: &str) -> Result<(PathBuf, fs::File)> {
        let path = self.path.join(name);
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| format!("cannot create evidence {}: {error}", path.display()))?;
        let meta = fs::symlink_metadata(&path)
            .map_err(|error| format!("capture evidence {}: {error}", path.display()))?;
        self.files.push(OwnedFile {
            path: path.clone(),
            dev: meta.dev(),
            ino: meta.ino(),
        });
        Ok((path, file))
    }

    pub fn remove_root(&mut self, root: &Path) -> Result<()> {
        let index = self
            .roots
            .iter()
            .position(|owned| owned.path == root)
            .ok_or_else(|| format!("root {} was not registered", root.display()))?;
        let owned = self.roots.remove(index);
        remove_owned_root(&owned)
    }

    pub fn cleanup(&self) -> CleanupReport {
        let mut report = CleanupReport {
            removed_roots: 0,
            removed_files: 0,
            workspace_removed: false,
            preserved: Vec::new(),
            refused: None,
        };
        let meta = match fs::symlink_metadata(&self.path) {
            Ok(meta) => meta,
            Err(error) => {
                report.refused = Some(format!("workspace disappeared: {error}"));
                return report;
            }
        };
        if !meta.file_type().is_dir() || meta.dev() != self.dev || meta.ino() != self.ino {
            report.refused = Some("workspace directory identity changed; nothing removed".into());
            return report;
        }
        for owned in &self.roots {
            match remove_owned_root(owned) {
                Ok(()) => report.removed_roots += 1,
                Err(reason) => report
                    .preserved
                    .push(format!("{}: {reason}", owned.path.display())),
            }
        }
        for owned in &self.files {
            match remove_owned_file(owned) {
                Ok(()) => report.removed_files += 1,
                Err(reason) => report
                    .preserved
                    .push(format!("{}: {reason}", owned.path.display())),
            }
        }
        if !report.preserved.is_empty() {
            report.refused = Some("workspace retained because entries were preserved".into());
            return report;
        }
        let entries = match list(&self.path) {
            Ok(entries) => entries,
            Err(error) => {
                report.refused = Some(format!("cannot list workspace: {error}"));
                return report;
            }
        };
        if !entries.is_empty() {
            report.preserved.extend(
                entries
                    .iter()
                    .map(|name| self.path.join(name).display().to_string()),
            );
            report.refused = Some("workspace still has entries; workspace retained".into());
            return report;
        }
        match fs::remove_dir(&self.path) {
            Ok(()) => report.workspace_removed = true,
            Err(error) => report.refused = Some(format!("cannot remove empty workspace: {error}")),
        }
        report
    }
}

fn remove_owned_root(owned: &OwnedRoot) -> Result<()> {
    let meta = match fs::symlink_metadata(&owned.path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("cannot stat root: {error}")),
    };
    if !meta.file_type().is_dir() || meta.dev() != owned.dev || meta.ino() != owned.ino {
        return Err(format!(
            "root {} ({}) identity changed; preserved",
            owned.path.display(),
            owned.label
        ));
    }
    let entries = list(&owned.path)?;
    if entries != [AUTHORITY_FILE] {
        return Err(format!(
            "root {} ({}) has unexpected entries {entries:?}; preserved",
            owned.path.display(),
            owned.label
        ));
    }
    let authority = owned.path.join(AUTHORITY_FILE);
    let authority_meta = fs::symlink_metadata(&authority)
        .map_err(|error| format!("cannot stat authority: {error}"))?;
    if !authority_meta.file_type().is_file()
        || authority_meta.dev() != owned.authority_dev
        || authority_meta.ino() != owned.authority_ino
    {
        return Err("authority identity changed; preserved".into());
    }
    fs::remove_file(&authority).map_err(|error| format!("cannot remove authority: {error}"))?;
    if !list(&owned.path)?.is_empty() {
        return Err("root gained entries after removing authority; retained".into());
    }
    fs::remove_dir(&owned.path).map_err(|error| format!("cannot remove empty root: {error}"))
}

fn remove_owned_file(owned: &OwnedFile) -> Result<()> {
    let meta = match fs::symlink_metadata(&owned.path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("cannot stat evidence file: {error}")),
    };
    if !meta.file_type().is_file() || meta.dev() != owned.dev || meta.ino() != owned.ino {
        return Err("evidence file identity changed; preserved".into());
    }
    fs::remove_file(&owned.path).map_err(|error| format!("cannot remove evidence: {error}"))
}

fn list(path: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(path).map_err(|error| format!("cannot list entries: {error}"))? {
        names.push(
            entry
                .map_err(|error| format!("cannot read entry: {error}"))?
                .file_name()
                .to_string_lossy()
                .into_owned(),
        );
    }
    names.sort();
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_only_a_captured_root_and_empty_workspace() {
        let temp = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::create(temp.path(), "test").unwrap();
        let root = workspace.root_path(0, "cell");
        fs::create_dir(&root).unwrap();
        fs::write(root.join(AUTHORITY_FILE), b"authority").unwrap();
        workspace.register_root(&root, "owned").unwrap();
        workspace.remove_root(&root).unwrap();
        assert!(!root.exists());
        let report = workspace.cleanup();
        assert!(report.refused.is_none(), "{report:?}");
        assert!(report.workspace_removed);
    }

    #[test]
    fn existing_root_is_refused_before_work() {
        let temp = tempfile::tempdir().unwrap();
        let workspace = Workspace::create(temp.path(), "test").unwrap();
        let root = workspace.root_path(0, "cell");
        fs::create_dir(&root).unwrap();
        let error = ensure_fresh_root(&root).unwrap_err();
        assert!(error.contains("existing cell root"), "{error}");
        assert!(ensure_fresh_root(&workspace.root_path(1, "cell")).is_ok());
    }

    #[test]
    fn unknown_entry_is_preserved() {
        let temp = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::create(temp.path(), "test").unwrap();
        let root = workspace.root_path(0, "cell");
        fs::create_dir(&root).unwrap();
        fs::write(root.join(AUTHORITY_FILE), b"authority").unwrap();
        fs::write(root.join("keep.txt"), b"unknown").unwrap();
        workspace.register_root(&root, "owned").unwrap();
        assert!(workspace.remove_root(&root).is_err());
        assert!(root.join("keep.txt").exists());
        assert!(root.exists());
    }

    #[test]
    fn evidence_identity_is_checked_before_removal() {
        let temp = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::create(temp.path(), "test").unwrap();
        let (path, file) = workspace.create_evidence("evidence.ndjson").unwrap();
        drop(file);
        fs::remove_file(&path).unwrap();
        fs::write(&path, b"replacement").unwrap();
        let report = workspace.cleanup();
        assert!(report.refused.is_some());
        assert!(path.exists());
    }
}
