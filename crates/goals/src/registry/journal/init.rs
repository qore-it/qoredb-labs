//! Publish the first entry and the directory together, without exposing an empty ledger.
use super::*;
use rustix::fs::mkdirat;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

pub(super) fn create(
    path: &Path,
    build: impl FnOnce(&[Vec<u8>]) -> Result<Vec<u8>, GoalError>,
) -> Result<String, GoalError> {
    let name = path
        .file_name()
        .ok_or_else(|| invalid("expected a ledger directory name"))?;
    let parent_path = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = open_dir(parent_path)?;
    let temporary = format!(
        ".qoredb-init-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    if name == temporary.as_str() {
        return Err(invalid("reserved temporary ledger name"));
    }
    mkdirat(&parent, &temporary, Mode::from_raw_mode(0o700)).map_err(io_error)?;
    let mut staged = None;
    let mut published = false;
    let result = (|| {
        let dir = staged.insert(File::from(
            openat(&parent, &temporary, DIR_FLAGS, Mode::empty()).map_err(io_error)?,
        ));
        let _lock = acquire_exclusive(dir, path)?;
        let head = append_locked(dir, EMPTY, build)?;
        renameat_with(&parent, &temporary, &parent, name, RenameFlags::NOREPLACE).map_err(|e| {
            invalid(format!(
                "cannot publish new ledger {}: {e}; inspect before retrying",
                path.display()
            ))
        })?;
        published = true;
        parent.sync_all().map_err(|e| {
            invalid(format!(
                "published {} but parent sync failed: {e}; inspect before retrying",
                path.display()
            ))
        })?;
        Ok(head)
    })();
    if !published && let Err(error) = &result {
        if let Some(dir) = staged {
            let _ = unlinkat(&dir, "00000001.json", AtFlags::empty());
        }
        unlinkat(&parent, &temporary, AtFlags::REMOVEDIR).map_err(|e| {
            invalid(format!(
                "{error}; failed to remove {temporary}: {e}; inspect before retrying"
            ))
        })?;
        parent.sync_all()?;
    }
    result
}
