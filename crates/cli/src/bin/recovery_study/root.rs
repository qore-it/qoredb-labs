//! Fresh disposable roots and identity-checked cleanup.
//!
//! The study never creates a store over an existing path. Cleanup removes only
//! directories captured by this invocation, only while their directory identity
//! is unchanged and the only entry is the exact authority file it created.
//! Held O_PATH descriptors pin the captured inodes so a dropped path cannot be
//! replaced with a new object that reuses the same device/inode.
//!
//! The child executable is pinned without retaining a writable descriptor.

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::Result;

#[path = "../scratch/identity.rs"]
mod identity;
use identity::{Held, Identity};

pub const AUTHORITY_FILE: &str = "store.qdb";

pub struct OwnedRoot {
    pub path: PathBuf,
    pub label: String,
    dir: Held,
    authority: Held,
}

struct OwnedFile {
    path: PathBuf,
    held: Held,
}

pub struct Workspace {
    path: PathBuf,
    dir: Held,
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
                    let dir = Held::open_dir(&path)?;
                    return Ok(Self {
                        path,
                        dir,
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
            .set_permissions(fs::Permissions::from_mode(0o755))
            .map_err(|error| format!("cannot set child executable mode: {error}"))?;
        output
            .sync_all()
            .map_err(|error| format!("cannot sync child executable: {error}"))?;
        let created = Identity::from_file(&output, identity::Kind::RegularFile)?;
        let held = self.dir.open_child_file("child-executable")?;
        if held.identity != created {
            return Err("child executable was replaced during staging; preserved".into());
        }
        drop(output);
        self.executable = Some(OwnedFile {
            path: destination.clone(),
            held,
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
        let name = child_name(&self.path, &root)?;
        let dir = self.dir.open_child_dir(&name)?;
        let authority = dir.open_child_file(AUTHORITY_FILE)?;
        self.roots.push(OwnedRoot {
            path: root,
            label: label.to_string(),
            dir,
            authority,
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
        match self.dir.check_path(&self.path) {
            Ok(Some(true)) => {}
            Ok(None) => {
                report.refused = Some("workspace disappeared".into());
                return report;
            }
            Ok(Some(false)) => {
                report.refused =
                    Some("workspace directory identity changed; nothing removed".into());
                return report;
            }
            Err(error) => {
                report.refused = Some(error);
                return report;
            }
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
                Err(reason) => report
                    .preserved
                    .push(format!("{}: {reason}", executable.path.display())),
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
}

fn remove_owned_file(owned: &OwnedFile) -> std::result::Result<(), String> {
    match owned.held.check_path(&owned.path)? {
        None => Ok(()),
        Some(true) => {
            fs::remove_file(&owned.path).map_err(|error| format!("cannot remove file: {error}"))
        }
        Some(false) => Err("file identity changed; preserved".into()),
    }
}

fn remove_owned_root(owned: &OwnedRoot) -> std::result::Result<(), String> {
    match owned.dir.check_path(&owned.path)? {
        Some(true) => {}
        None => return Ok(()),
        Some(false) => {
            return Err(format!(
                "root {} ({}) identity changed; preserved",
                owned.path.display(),
                owned.label
            ));
        }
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
    match owned.authority.check_path(&authority)? {
        Some(true) => {}
        None => return Err("authority disappeared; preserved".into()),
        Some(false) => return Err("authority identity changed; preserved".into()),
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

fn child_name(parent: &Path, path: &Path) -> std::result::Result<String, String> {
    let relative = path
        .strip_prefix(parent)
        .map_err(|_| format!("path {} is outside the workspace", path.display()))?;
    let name = relative
        .to_str()
        .ok_or_else(|| format!("path {} is not valid UTF-8", path.display()))?;
    if name.is_empty() || name.contains('/') {
        return Err(format!(
            "path {} is not a direct workspace child",
            path.display()
        ));
    }
    Ok(name.to_string())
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
    fn authority_replacement_is_preserved() {
        let temp = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::create(temp.path(), "test").unwrap();
        let root = workspace.root_path("1", 0, "scan", "clean");
        fs::create_dir(&root).unwrap();
        let authority = root.join(AUTHORITY_FILE);
        fs::write(&authority, b"authority").unwrap();
        workspace.register(root.clone(), "owned").unwrap();
        fs::remove_file(&authority).unwrap();
        fs::write(&authority, b"replacement").unwrap();
        let report = workspace.cleanup();
        assert!(report.refused.is_some());
        assert!(root.exists());
        assert!(authority.exists());
    }

    #[test]
    fn executable_replacement_is_preserved() {
        let temp = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::create(temp.path(), "test").unwrap();
        let executable = workspace.stage_executable().unwrap();
        fs::remove_file(&executable).unwrap();
        fs::write(&executable, b"replacement").unwrap();
        let report = workspace.cleanup();
        assert!(report.refused.is_some());
        assert!(!report.removed_executable);
        assert!(executable.exists());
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
