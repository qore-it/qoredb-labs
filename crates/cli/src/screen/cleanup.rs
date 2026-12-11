//! Identity-checked cleanup for the fresh, single-authority-file screen root.
//!
//! Cleanup never enumerates recursively. It removes the exact regular authority
//! file created by this run, then the root only if it is still the same
//! directory identity and is empty. Extra, swapped or externally changed
//! entries are preserved and the cleanup is refused.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub const AUTHORITY_FILE: &str = "store.qdb";

pub struct Owned {
    pub root: PathBuf,
    root_dev: u64,
    root_ino: u64,
    authority_dev: u64,
    authority_ino: u64,
}

pub struct Cleanup {
    pub removed_authority: bool,
    pub root_removed: bool,
    pub preserved_entries: Vec<String>,
    pub refused: Option<String>,
}

fn invalid(message: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, message)
}

/// Capture the root directory and authority file identities immediately after
/// the store is created.
pub fn capture(root: &Path) -> std::io::Result<Owned> {
    let root_meta = fs::symlink_metadata(root)?;
    if !root_meta.file_type().is_dir() {
        return Err(invalid("screen root is not a real directory"));
    }
    let authority = root.join(AUTHORITY_FILE);
    let authority_meta = fs::symlink_metadata(&authority)?;
    if !authority_meta.file_type().is_file() {
        return Err(invalid("store authority is not a regular file"));
    }
    Ok(Owned {
        root: root.to_path_buf(),
        root_dev: root_meta.dev(),
        root_ino: root_meta.ino(),
        authority_dev: authority_meta.dev(),
        authority_ino: authority_meta.ino(),
    })
}

fn entries(root: &Path) -> std::io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(root)? {
        names.push(entry?.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

fn refuse(reason: impl Into<String>, preserved: Vec<String>) -> Cleanup {
    Cleanup {
        removed_authority: false,
        root_removed: false,
        preserved_entries: preserved,
        refused: Some(reason.into()),
    }
}

pub fn cleanup(owned: &Owned) -> std::io::Result<Cleanup> {
    let root_meta = fs::symlink_metadata(&owned.root)?;
    if !root_meta.file_type().is_dir()
        || root_meta.dev() != owned.root_dev
        || root_meta.ino() != owned.root_ino
    {
        return Ok(refuse(
            "root directory identity changed; nothing removed",
            entries(&owned.root).unwrap_or_default(),
        ));
    }
    let names = entries(&owned.root)?;
    if names.len() != 1 || names[0] != AUTHORITY_FILE {
        return Ok(refuse("unexpected entries present; nothing removed", names));
    }
    let authority = owned.root.join(AUTHORITY_FILE);
    let authority_meta = fs::symlink_metadata(&authority)?;
    if !authority_meta.file_type().is_file()
        || authority_meta.dev() != owned.authority_dev
        || authority_meta.ino() != owned.authority_ino
    {
        return Ok(refuse("authority identity changed; nothing removed", names));
    }
    fs::remove_file(&authority)?;
    let mut cleanup = Cleanup {
        removed_authority: true,
        root_removed: false,
        preserved_entries: Vec::new(),
        refused: None,
    };
    let root_after = fs::symlink_metadata(&owned.root)?;
    if root_after.dev() != owned.root_dev || root_after.ino() != owned.root_ino {
        cleanup.refused = Some("root changed after removing authority; root retained".into());
        return Ok(cleanup);
    }
    if fs::read_dir(&owned.root)?.next().is_none() {
        fs::remove_dir(&owned.root)?;
        cleanup.root_removed = true;
    } else {
        cleanup.refused = Some("root not empty after removing authority; root retained".into());
    }
    Ok(cleanup)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned_root(temp: &tempfile::TempDir) -> (PathBuf, Owned) {
        let root = temp.path().join("root");
        fs::create_dir(&root).unwrap();
        fs::write(root.join(AUTHORITY_FILE), b"authority").unwrap();
        let owned = capture(&root).unwrap();
        (root, owned)
    }

    #[test]
    fn removes_only_the_captured_authority_then_empty_root() {
        let temp = tempfile::tempdir().unwrap();
        let (root, owned) = owned_root(&temp);
        let cleanup = cleanup(&owned).unwrap();
        assert!(cleanup.removed_authority);
        assert!(cleanup.root_removed);
        assert!(cleanup.refused.is_none());
        assert!(!root.exists());
    }

    #[test]
    fn unexpected_extra_entry_is_preserved_and_cleanup_refused() {
        let temp = tempfile::tempdir().unwrap();
        let (root, owned) = owned_root(&temp);
        fs::write(root.join("externally-added.txt"), b"keep me").unwrap();
        let cleanup = cleanup(&owned).unwrap();
        assert!(!cleanup.removed_authority);
        assert!(!cleanup.root_removed);
        assert!(cleanup.refused.is_some());
        assert_eq!(
            cleanup.preserved_entries,
            ["externally-added.txt", AUTHORITY_FILE]
        );
        assert_eq!(
            fs::read(root.join("externally-added.txt")).unwrap(),
            b"keep me"
        );
        assert!(root.join(AUTHORITY_FILE).exists());
    }

    #[test]
    fn replaced_authority_inode_is_preserved_and_cleanup_refused() {
        let temp = tempfile::tempdir().unwrap();
        let (root, owned) = owned_root(&temp);
        let replacement = temp.path().join("replacement");
        fs::write(&replacement, b"different inode").unwrap();
        fs::rename(&replacement, root.join(AUTHORITY_FILE)).unwrap();
        let cleanup = cleanup(&owned).unwrap();
        assert!(!cleanup.removed_authority);
        assert!(!cleanup.root_removed);
        assert!(cleanup.refused.is_some());
        assert_eq!(
            fs::read(root.join(AUTHORITY_FILE)).unwrap(),
            b"different inode"
        );
    }

    #[test]
    fn swapped_root_is_preserved_and_cleanup_refused() {
        let temp = tempfile::tempdir().unwrap();
        let (root, owned) = owned_root(&temp);
        fs::rename(&root, temp.path().join("old-root")).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(root.join(AUTHORITY_FILE), b"new root").unwrap();
        let cleanup = cleanup(&owned).unwrap();
        assert!(!cleanup.removed_authority);
        assert!(!cleanup.root_removed);
        assert!(cleanup.refused.is_some());
        assert_eq!(fs::read(root.join(AUTHORITY_FILE)).unwrap(), b"new root");
    }
}
