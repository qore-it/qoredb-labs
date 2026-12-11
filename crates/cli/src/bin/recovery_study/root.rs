//! Fresh disposable roots and identity-checked cleanup.
//!
//! The study never creates a store over an existing path. Cleanup removes only
//! directories captured by this invocation, only while their directory identity
//! is unchanged and the only entry is the exact authority file it created.

use std::fs;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::Result;

pub const AUTHORITY_FILE: &str = "store.qdb";

pub struct OwnedRoot {
    pub path: PathBuf,
    pub label: String,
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
    executable: Option<OwnedFile>,
}

#[derive(Debug)]
pub struct CleanupReport {
    pub removed_roots: usize,
    pub removed_executable: bool,
    pub root_dirs_removed: bool,
    pub workspace_removed: bool,
    pub preserved: Vec<String>,
    pub refused: Option<String>,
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
                "qoredb-recovery-study-{}-{nanos}-{attempt}-{label}",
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
                        executable: None,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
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

    #[cfg(test)]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Copy the running executable into the invocation workspace and spawn that
    /// stable copy for every child. A concurrent rebuild can replace or unlink
    /// the original target path while a long study is still running.
    pub fn stage_executable(&mut self) -> Result<PathBuf> {
        let destination = self.path.join("child-executable");
        if fs::symlink_metadata(&destination).is_ok() {
            return Err("workspace already contains child-executable".into());
        }
        let mut source = fs::File::open("/proc/self/exe")
            .or_else(|_| std::env::current_exe().and_then(fs::File::open))
            .map_err(|error| format!("cannot open running executable: {error}"))?;
        let mut output = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)
            .map_err(|error| format!("cannot create child executable: {error}"))?;
        std::io::copy(&mut source, &mut output)
            .map_err(|error| format!("cannot copy child executable: {error}"))?;
        output
            .flush()
            .map_err(|error| format!("cannot flush child executable: {error}"))?;
        output
            .sync_all()
            .map_err(|error| format!("cannot sync child executable: {error}"))?;
        fs::set_permissions(&destination, fs::Permissions::from_mode(0o755))
            .map_err(|error| format!("cannot set child executable mode: {error}"))?;
        let meta = fs::symlink_metadata(&destination)
            .map_err(|error| format!("cannot stat child executable: {error}"))?;
        if !meta.file_type().is_file() {
            return Err("child executable was not created as a regular file".into());
        }
        self.executable = Some(OwnedFile {
            path: destination.clone(),
            dev: meta.dev(),
            ino: meta.ino(),
        });
        Ok(destination)
    }

    /// A fresh root path inside this workspace. The store helper must create it;
    /// this function never creates or opens the directory.
    pub fn root_path(&self, label: &str, repeat: u32, mode: &str, behavior: &str) -> PathBuf {
        self.path
            .join(format!("size-{label}-repeat-{repeat}-{mode}-{behavior}"))
    }

    pub fn register(&mut self, root: PathBuf, label: &str) -> Result<()> {
        let root_meta = fs::symlink_metadata(&root)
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
            path: root,
            label: label.to_string(),
            dev: root_meta.dev(),
            ino: root_meta.ino(),
            authority_dev: authority_meta.dev(),
            authority_ino: authority_meta.ino(),
        });
        Ok(())
    }

    pub fn cleanup(&self) -> CleanupReport {
        let mut report = CleanupReport {
            removed_roots: 0,
            removed_executable: false,
            root_dirs_removed: true,
            workspace_removed: false,
            preserved: Vec::new(),
            refused: None,
        };
        if let Err(reason) = self.check_workspace_identity() {
            report.refused = Some(reason);
            return report;
        }
        for owned in &self.roots {
            match remove_owned_root(owned) {
                Ok(()) => report.removed_roots += 1,
                Err(reason) => {
                    report.root_dirs_removed = false;
                    report
                        .preserved
                        .push(format!("{}: {reason}", owned.path.display()));
                }
            }
        }
        if let Some(executable) = &self.executable {
            match remove_owned_file(executable) {
                Ok(()) => report.removed_executable = true,
                Err(reason) => {
                    report
                        .preserved
                        .push(format!("{}: {reason}", executable.path.display()));
                }
            }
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
                    .map(|entry| self.path.join(entry).display().to_string()),
            );
            report.refused = Some("workspace still has entries; workspace retained".into());
            return report;
        }
        if report.preserved.is_empty() {
            match fs::remove_dir(&self.path) {
                Ok(()) => report.workspace_removed = true,
                Err(error) => {
                    report.refused = Some(format!("cannot remove empty workspace: {error}"));
                }
            }
        }
        report
    }

    fn check_workspace_identity(&self) -> std::result::Result<(), String> {
        let meta = fs::symlink_metadata(&self.path)
            .map_err(|error| format!("workspace disappeared: {error}"))?;
        if !meta.file_type().is_dir() || meta.dev() != self.dev || meta.ino() != self.ino {
            return Err("workspace directory identity changed; nothing removed".into());
        }
        Ok(())
    }
}

fn remove_owned_file(owned: &OwnedFile) -> std::result::Result<(), String> {
    let meta = match fs::symlink_metadata(&owned.path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("cannot stat file: {error}")),
    };
    if !meta.file_type().is_file() || meta.dev() != owned.dev || meta.ino() != owned.ino {
        return Err("file identity changed; preserved".into());
    }
    fs::remove_file(&owned.path).map_err(|error| format!("cannot remove file: {error}"))
}

fn remove_owned_root(owned: &OwnedRoot) -> std::result::Result<(), String> {
    let meta = match fs::symlink_metadata(&owned.path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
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
    if list(&owned.path)?.is_empty() {
        fs::remove_dir(&owned.path)
            .map_err(|error| format!("cannot remove empty root: {error}"))?;
    } else {
        return Err("root gained entries after removing authority; retained".into());
    }
    Ok(())
}

fn list(path: &Path) -> std::result::Result<Vec<String>, String> {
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
    fn removes_only_a_captured_root_with_the_single_authority_and_empty_workspace() {
        let temp = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::create(temp.path(), "test").unwrap();
        let root = workspace.root_path("1", 0, "scan", "clean");
        fs::create_dir(&root).unwrap();
        fs::write(root.join(AUTHORITY_FILE), b"authority").unwrap();
        workspace.register(root.clone(), "owned").unwrap();
        let report = workspace.cleanup();
        assert!(report.refused.is_none(), "{report:?}");
        assert_eq!(report.removed_roots, 1);
        assert!(report.root_dirs_removed);
        assert!(report.workspace_removed);
        assert!(!root.exists());
    }

    #[test]
    fn unknown_entry_in_a_root_is_preserved() {
        let temp = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::create(temp.path(), "test").unwrap();
        let root = workspace.root_path("1", 0, "scan", "clean");
        fs::create_dir(&root).unwrap();
        fs::write(root.join(AUTHORITY_FILE), b"authority").unwrap();
        fs::write(root.join("keep.txt"), b"unknown").unwrap();
        workspace.register(root.clone(), "owned").unwrap();
        let report = workspace.cleanup();
        assert!(report.refused.is_some());
        assert_eq!(report.removed_roots, 0);
        assert!(!report.root_dirs_removed);
        assert!(root.join("keep.txt").exists());
        assert!(root.exists());
        assert!(workspace.path().exists());
    }

    #[test]
    fn unknown_directory_in_the_workspace_is_preserved() {
        let temp = tempfile::tempdir().unwrap();
        let workspace = Workspace::create(temp.path(), "test").unwrap();
        fs::create_dir(workspace.path().join("unexpected")).unwrap();
        let report = workspace.cleanup();
        assert!(report.refused.is_some());
        assert!(!report.workspace_removed);
        assert!(workspace.path().join("unexpected").exists());
    }
}
