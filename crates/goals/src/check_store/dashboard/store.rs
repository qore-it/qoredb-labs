//! Bounded append-only storage for one plan's check-store history.

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use qoredb_goals::GoalError;
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};

use super::Coverage;
use validate::validate_entries;

mod validate;

pub(super) const HISTORY_SCHEMA: &str = "qoredb-goals/check-store-history/v1";
const HISTORY_MARKER: &str = "qoredb-goals/check-store-history/v1\n";
const MARKER_FILE: &str = "history.marker";
const ENTRIES_DIR: &str = "entries";
const LOCK_FILE: &str = ".lock";
const MAX_ENTRIES: usize = 4096;
const MAX_ENTRY_BYTES: u64 = 1024 * 1024;
const MAX_HISTORY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ID_BYTES: usize = 64;
const MAX_PAIRS: u64 = 24;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Check {
    pub(super) id: String,
    pub(super) status: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Counts {
    pub(super) total: u64,
    pub(super) passed: u64,
    pub(super) failed: u64,
    pub(super) untested: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Metrics {
    pub(super) commands: u64,
    pub(super) measured_ms_total: u64,
    pub(super) wall_ms: u64,
    pub(super) store_logical_bytes: Option<u64>,
    pub(super) store_physical_bytes: Option<u64>,
    pub(super) paired: Option<Paired>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) ranges: Option<super::ranges::Totals>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) group_publication: Option<crate::bench_server::report::Publication>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) maintenance: Option<crate::check_store::maintenance::Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) partition: Option<crate::check_store::partition::Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) tier: Option<crate::check_store::tier::Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) tier_read: Option<crate::check_store::tier_read::Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) tier_cache: Option<crate::check_store::tier_cache::Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) tier_mirror: Option<crate::check_store::tier_mirror::Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) tier_pool: Option<crate::check_store::tier_pool::Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) tier_donors: Option<crate::check_store::donors::Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) compact: Option<crate::check_store::compact::Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) tier_code: Option<crate::check_store::tier_code::Observation>,
    /// Kept optional so every earlier history entry still loads unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) packing: Option<crate::check_store::packing::Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) packing_plan: Option<crate::check_store::packing_plan::Observation>,
    /// Kept optional so every earlier history entry still loads unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) proofs: Option<crate::check_store::proofs::Observation>,
    /// Kept optional so every earlier history entry still loads unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) placement: Option<crate::check_store::placement::Observation>,
    /// Kept optional so every earlier history entry still loads unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) window: Option<crate::check_store::window::Observation>,
    /// Kept optional so every earlier history entry still loads unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) scrub: Option<crate::check_store::scrub::Observation>,
    /// Kept optional so every earlier history entry still loads unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) extent: Option<crate::check_store::extent::Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) reflink: Option<Box<crate::check_store::reflink::Observation>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Paired {
    pub(super) queries: u64,
    pub(super) index_decoded_bytes: u64,
    pub(super) scan_decoded_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub(super) schema: String,
    pub(super) sequence: u64,
    pub(super) previous: Option<String>,
    pub(super) report_sha256: String,
    pub(super) report_schema: String,
    pub(super) status: String,
    pub(super) plan_sha256: String,
    pub(super) plan_bytes: u64,
    pub(super) binary_sha256: String,
    pub(super) binary_bytes: u64,
    pub(super) counts: Counts,
    pub(super) checks: Vec<Check>,
    pub(super) coverage: Coverage,
    pub(super) metrics: Metrics,
}

pub(super) struct History {
    root: PathBuf,
    lock: File,
    pub(super) entries: Vec<Entry>,
    bytes: u64,
}

impl Drop for History {
    fn drop(&mut self) {
        let _ = self.lock.unlock();
    }
}

impl History {
    pub(super) fn open(root: &Path, create: bool) -> Result<Self, GoalError> {
        prepare_root(root, create)?;
        let lock_path = root.join(LOCK_FILE);
        let lock_existed = lock_path.exists();
        if !create && !lock_existed {
            return Err(GoalError::NotFound(
                "no check-store history at the supplied path".into(),
            ));
        }
        let lock = acquire_lock(&lock_path, create)?;
        let marker = root.join(MARKER_FILE);
        match fs::symlink_metadata(&marker) {
            Ok(meta) => {
                if meta.file_type().is_symlink()
                    || !meta.is_file()
                    || meta.len() != HISTORY_MARKER.len() as u64
                    || fs::read(&marker)? != HISTORY_MARKER.as_bytes()
                {
                    return Err(GoalError::Invalid(
                        "history marker is not a regular file of this version".into(),
                    ));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && create => {
                init(root, lock_existed)?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(GoalError::NotFound(
                    "no check-store history at the supplied path".into(),
                ));
            }
            Err(error) => return Err(error.into()),
        }
        for item in fs::read_dir(root)? {
            let file = item?.file_name();
            if file != LOCK_FILE && file != MARKER_FILE && file != ENTRIES_DIR {
                return Err(GoalError::Invalid(
                    "unexpected file in check-store history".into(),
                ));
            }
        }
        let (entries, bytes) = read_entries(root)?;
        Ok(Self {
            root: root.to_path_buf(),
            lock,
            entries,
            bytes,
        })
    }

    pub(super) fn append(&mut self, mut entry: Entry) -> Result<(), GoalError> {
        if let Some(old) = self
            .entries
            .iter()
            .find(|old| old.report_sha256 == entry.report_sha256)
        {
            entry.sequence = old.sequence;
            entry.previous.clone_from(&old.previous);
            return if *old == entry {
                Ok(())
            } else {
                Err(GoalError::Invalid(
                    "a different entry already claims this report digest".into(),
                ))
            };
        }
        if let Some(last) = self.entries.last() {
            if last.plan_sha256 != entry.plan_sha256 {
                return Err(GoalError::Invalid(
                    "history is bound to another plan digest; use a different --history directory"
                        .into(),
                ));
            }
            entry.previous = Some(sha256_hex(&serde_json::to_vec(last)?));
            let current: BTreeSet<&str> = entry.checks.iter().map(|c| c.id.as_str()).collect();
            for check in &last.checks {
                if !current.contains(check.id.as_str()) {
                    return Err(GoalError::Invalid(
                        "report lost checks present in earlier entries".into(),
                    ));
                }
            }
        }
        if self.entries.len() >= MAX_ENTRIES {
            return Err(GoalError::Invalid(
                "history entry count bound reached".into(),
            ));
        }
        entry.sequence = self.entries.len() as u64 + 1;
        let bytes = serde_json::to_vec(&entry)?;
        if bytes.is_empty() || bytes.len() as u64 > MAX_ENTRY_BYTES {
            return Err(GoalError::Invalid(
                "history entry exceeds its size bound".into(),
            ));
        }
        if self.bytes.saturating_add(bytes.len() as u64) > MAX_HISTORY_BYTES {
            return Err(GoalError::Invalid("history byte budget reached".into()));
        }
        write_entry(&self.root, &entry, &bytes)?;
        self.bytes += bytes.len() as u64;
        self.entries.push(entry);
        Ok(())
    }
}

fn init(root: &Path, lock_existed: bool) -> Result<(), GoalError> {
    for item in fs::read_dir(root)? {
        let item = item?;
        if item.file_name() != LOCK_FILE {
            if !lock_existed {
                let _ = fs::remove_file(root.join(LOCK_FILE));
            }
            return Err(GoalError::Invalid(
                "directory is not an empty path or a check-store history".into(),
            ));
        }
    }
    fs::create_dir(root.join(ENTRIES_DIR))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(MARKER_FILE))?;
    file.write_all(HISTORY_MARKER.as_bytes())?;
    file.sync_all()?;
    sync_dir(root)
}

fn prepare_root(root: &Path, create: bool) -> Result<(), GoalError> {
    match fs::symlink_metadata(root) {
        Ok(meta) if meta.file_type().is_symlink() => Err(GoalError::Invalid(
            "history path may not be a symlink".into(),
        )),
        Ok(meta) if !meta.is_dir() => {
            Err(GoalError::Invalid("history path is not a directory".into()))
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && create => {
            fs::create_dir(root)?;
            sync_dir(
                root.parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(Path::new(".")),
            )?;
            prepare_root(root, false)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(GoalError::NotFound(
            "no check-store history at the supplied path".into(),
        )),
        Err(error) => Err(error.into()),
    }
}

fn acquire_lock(path: &Path, create: bool) -> Result<File, GoalError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => {
            return Err(GoalError::Invalid(
                "history lock is not a regular file".into(),
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(create)
        .truncate(false)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(GoalError::Invalid(
            "history is locked by another writer".into(),
        )),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

fn read_entries(root: &Path) -> Result<(Vec<Entry>, u64), GoalError> {
    let dir = root.join(ENTRIES_DIR);
    let meta = fs::symlink_metadata(&dir)
        .map_err(|_| GoalError::Invalid("history has a marker but no entries directory".into()))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(GoalError::Invalid(
            "history entries path is not a real directory".into(),
        ));
    }
    let mut entries = Vec::new();
    let mut total = 0u64;
    for (index, item) in fs::read_dir(&dir)?.enumerate() {
        if index >= MAX_ENTRIES * 2 {
            return Err(GoalError::Invalid(
                "history directory exceeds its scan bound".into(),
            ));
        }
        let item = item?;
        let name = item
            .file_name()
            .into_string()
            .map_err(|_| GoalError::Invalid("history filename is not UTF-8".into()))?;
        let kind = item.file_type()?;
        if kind.is_symlink() || !kind.is_file() {
            return Err(GoalError::Invalid(
                "history entries require regular files".into(),
            ));
        }
        if name.starts_with(".tmp-") {
            continue;
        }
        let (sequence, digest) = parse_name(&name)?;
        let size = item.metadata()?.len();
        if size > MAX_ENTRY_BYTES {
            return Err(GoalError::Invalid(format!(
                "history entry {name} exceeds its size bound"
            )));
        }
        total += size;
        if entries.len() >= MAX_ENTRIES || total > MAX_HISTORY_BYTES {
            return Err(GoalError::Invalid("history exceeds its read budget".into()));
        }
        let mut bytes = Vec::new();
        File::open(item.path())?
            .take(size + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 != size {
            return Err(GoalError::Invalid(format!(
                "history entry {name} changed during read"
            )));
        }
        let entry: Entry = serde_json::from_slice(&bytes)
            .map_err(|error| GoalError::Invalid(format!("history entry {name}: {error}")))?;
        if entry.sequence != sequence
            || sha256_hex(&bytes) != digest
            || serde_json::to_vec(&entry)? != bytes
        {
            return Err(GoalError::Invalid(format!(
                "history entry {name} does not match its filename"
            )));
        }
        entries.push(entry);
    }
    entries.sort_by_key(|entry| entry.sequence);
    validate_entries(&entries)?;
    Ok((entries, total))
}

fn write_entry(root: &Path, entry: &Entry, bytes: &[u8]) -> Result<(), GoalError> {
    let dir = root.join(ENTRIES_DIR);
    let name = format!("{:06}-{}.json", entry.sequence, sha256_hex(bytes));
    let temp = dir.join(format!(".tmp-{}-{name}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    let published = dir.join(&name);
    if let Err(error) = fs::hard_link(&temp, &published) {
        let _ = fs::remove_file(&temp);
        return Err(if error.kind() == std::io::ErrorKind::AlreadyExists {
            GoalError::Invalid("history changed concurrently; entry already exists".into())
        } else {
            error.into()
        });
    }
    let _ = fs::remove_file(&temp);
    sync_dir(&dir)
}

fn parse_name(name: &str) -> Result<(u64, String), GoalError> {
    let stem = name
        .strip_suffix(".json")
        .ok_or_else(|| GoalError::Invalid(format!("history entry {name} is not JSON")))?;
    let (prefix, digest) = stem
        .split_once('-')
        .ok_or_else(|| GoalError::Invalid(format!("history entry {name} lacks a sequence")))?;
    if !prefix.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(GoalError::Invalid(format!(
            "history entry {name} has a malformed sequence"
        )));
    }
    let sequence: u64 = prefix
        .parse()
        .map_err(|_| GoalError::Invalid(format!("history entry {name} overflows")))?;
    if format!("{sequence:06}-{digest}.json") != name || !is_digest(digest) {
        return Err(GoalError::Invalid(format!(
            "history entry {name} has a bad prefix or digest"
        )));
    }
    Ok((sequence, digest.to_string()))
}

pub(super) fn count(checks: &[Check]) -> Counts {
    let number = |status: &str| checks.iter().filter(|c| c.status == status).count() as u64;
    Counts {
        total: checks.len() as u64,
        passed: number("pass"),
        failed: number("fail"),
        untested: number("unchecked"),
    }
}

pub(super) fn count_checks(checks: &[Check]) -> Result<(), GoalError> {
    let mut ids = BTreeSet::new();
    for check in checks {
        if check.id.is_empty()
            || check.id.len() > MAX_ID_BYTES
            || !check
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        {
            return Err(GoalError::Invalid("history check id is malformed".into()));
        }
        if !matches!(check.status.as_str(), "pass" | "fail" | "unchecked") {
            return Err(GoalError::Invalid(
                "history check status is malformed".into(),
            ));
        }
        if !ids.insert(check.id.as_str()) {
            return Err(GoalError::Invalid("history repeats a check id".into()));
        }
    }
    Ok(())
}

pub(super) fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn sync_dir(path: &Path) -> Result<(), GoalError> {
    File::open(path)?.sync_all()?;
    Ok(())
}
