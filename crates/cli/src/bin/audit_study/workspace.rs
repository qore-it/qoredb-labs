//! Fresh tool-owned scratch and identity-checked cleanup.
//!
//! Every cell root is created by the engine under a workspace allocated by this
//! invocation. Roots are removed after their cell is measured, only while the
//! directory identity and the sole `store.qdb` authority identity are
//! unchanged. Held O_PATH descriptors pin those inodes so a dropped path cannot
//! be replaced with a new object that reuses the same device/inode.
//!
//! Evidence files are removed only while their actual created descriptor still
//! names the same object; the held duplicate prevents inode reuse.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::Result;

#[path = "../scratch/identity.rs"]
mod identity;
use identity::{Held, Identity};

pub const AUTHORITY_FILE: &str = "store.qdb";

pub struct OwnedRoot {
    path: PathBuf,
    label: String,
    dir: Held,
    authority: Held,
}

struct OwnedFile {
    path: PathBuf,
    held: fs::File,
    identity: Identity,
}

pub struct Workspace {
    path: PathBuf,
    dir: Held,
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
                    let dir = Held::open_dir(&path)?;
                    return Ok(Self {
                        path,
                        dir,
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
        let name = child_name(&self.path, root)?;
        let dir = self.dir.open_child_dir(&name)?;
        let authority = dir.open_child_file(AUTHORITY_FILE)?;
        self.roots.push(OwnedRoot {
            path: root.to_path_buf(),
            label: label.to_string(),
            dir,
            authority,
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
        let held = match file.try_clone() {
            Ok(held) => held,
            Err(error) => {
                let _ = fs::remove_file(&path);
                return Err(format!("cannot duplicate evidence descriptor: {error}"));
            }
        };
        let identity = match Identity::from_file(&held, identity::Kind::RegularFile) {
            Ok(identity) => identity,
            Err(error) => {
                drop(held);
                drop(file);
                let _ = fs::remove_file(&path);
                return Err(format!("cannot capture evidence identity: {error}"));
            }
        };
        self.files.push(OwnedFile {
            path: path.clone(),
            held,
            identity,
        });
        Ok((path, file))
    }

    /// A registered, identity-checked scratch file such as the sync-load sidecar.
    pub fn create_sidecar(&mut self, name: &str) -> Result<(PathBuf, fs::File)> {
        self.create_evidence(name)
    }

    pub fn remove_file(&mut self, path: &Path) -> Result<()> {
        let index = self
            .files
            .iter()
            .position(|owned| owned.path == path)
            .ok_or_else(|| format!("file {} was not registered", path.display()))?;
        let owned = self.files.remove(index);
        remove_owned_file(&owned)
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
    if !list(&owned.path)?.is_empty() {
        return Err("root gained entries after removing authority; retained".into());
    }
    fs::remove_dir(&owned.path).map_err(|error| format!("cannot remove empty root: {error}"))
}

fn remove_owned_file(owned: &OwnedFile) -> Result<()> {
    let held = Identity::from_file(&owned.held, identity::Kind::RegularFile)?;
    if held != owned.identity {
        return Err("held evidence descriptor identity changed; preserved".into());
    }
    match owned.identity.matches_path(&owned.path)? {
        None => Ok(()),
        Some(true) => {
            fs::remove_file(&owned.path).map_err(|error| format!("cannot remove evidence: {error}"))
        }
        Some(false) => Err("evidence file identity changed; preserved".into()),
    }
}

fn child_name(parent: &Path, path: &Path) -> Result<String> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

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
        let original = file.metadata().unwrap();
        drop(file);
        fs::remove_file(&path).unwrap();
        fs::write(&path, b"replacement").unwrap();
        let replacement = fs::symlink_metadata(&path).unwrap();
        assert_ne!(
            (original.dev(), original.ino()),
            (replacement.dev(), replacement.ino()),
            "a held descriptor must prevent inode reuse"
        );
        let report = workspace.cleanup();
        assert!(report.refused.is_some());
        assert!(path.exists());
    }

    #[test]
    fn authority_replacement_is_preserved() {
        let temp = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::create(temp.path(), "test").unwrap();
        let root = workspace.root_path(0, "cell");
        fs::create_dir(&root).unwrap();
        let authority = root.join(AUTHORITY_FILE);
        fs::write(&authority, b"authority").unwrap();
        workspace.register_root(&root, "owned").unwrap();
        fs::remove_file(&authority).unwrap();
        fs::write(&authority, b"replacement").unwrap();
        let report = workspace.cleanup();
        assert!(report.refused.is_some());
        assert!(root.exists());
        assert!(authority.exists());
    }
}
