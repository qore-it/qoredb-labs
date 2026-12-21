//! Independent closed-store inventory, selector and handoff verification.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use qoredb::quorum::{Config, Head};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::Expected;

const INVENTORY_SCHEMA: &str = "d077-custody-inventory/v1";
const SELECTOR_SCHEMA: &str = "d077-custody-handoff/v1";
const MAX_FILE_BYTES: u64 = 16 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) path: String,
    pub(super) bytes: u64,
    pub(super) sha256: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Inventory {
    pub(super) entries: Vec<Entry>,
    pub(super) pin: String,
    pub(super) bytes: u64,
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from_digit(u32::from(byte >> 4), 16).expect("nibble"));
        out.push(char::from_digit(u32::from(byte & 0x0f), 16).expect("nibble"));
    }
    out
}

fn collect(dir: &Path, rel: &Path, out: &mut Vec<Entry>) -> Result<(), String> {
    let mut entries = fs::read_dir(dir)
        .map_err(|e| format!("read {}: {e}", dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    entries.sort_by_key(|entry| entry.file_name());
    for item in entries {
        let path = item.path();
        let name = item.file_name();
        let next = rel.join(&name);
        let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if meta.file_type().is_dir() {
            collect(&path, &next, out)?;
        } else if meta.file_type().is_file() {
            if meta.nlink() != 1 || meta.len() > MAX_FILE_BYTES {
                return Err(format!("invalid closed file {}", path.display()));
            }
            let raw = fs::read(&path).map_err(|e| e.to_string())?;
            if raw.len() as u64 != meta.len() {
                return Err(format!("changed file size {}", path.display()));
            }
            let mut hash = Sha256::new();
            hash.update(&raw);
            out.push(Entry {
                path: next.to_string_lossy().into_owned(),
                bytes: meta.len(),
                sha256: hash.finalize().into(),
            });
        } else {
            return Err(format!(
                "non-file entry in closed store: {}",
                path.display()
            ));
        }
    }
    Ok(())
}

impl Inventory {
    pub(super) fn capture(root: &Path) -> Result<Self, String> {
        let meta = fs::symlink_metadata(root).map_err(|e| e.to_string())?;
        if !meta.file_type().is_dir() || meta.file_type().is_symlink() {
            return Err(format!("{} is not a real directory", root.display()));
        }
        let mut entries = Vec::new();
        collect(root, Path::new(""), &mut entries)?;
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        let mut hash = Sha256::new();
        hash.update(INVENTORY_SCHEMA.as_bytes());
        hash.update([0]);
        hash.update((entries.len() as u64).to_le_bytes());
        let mut total = 0u64;
        for entry in &entries {
            hash.update(entry.path.as_bytes());
            hash.update([0]);
            hash.update(entry.bytes.to_le_bytes());
            hash.update(entry.sha256);
            total = total
                .checked_add(entry.bytes)
                .ok_or("inventory byte overflow")?;
        }
        Ok(Self {
            pin: hex(&hash.finalize()),
            entries,
            bytes: total,
        })
    }
}

pub(super) fn freeze_tree(root: &Path) -> Result<(), String> {
    let mut entries = fs::read_dir(root)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            freeze_tree(&path)?;
        } else {
            fs::set_permissions(&path, fs::Permissions::from_mode(0o400))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selector {
    pub(super) schema: String,
    pub(super) config: Config,
    pub(super) head: Head,
    pub(super) inventory: String,
    pub(super) files: usize,
}

impl Selector {
    pub(super) fn derive(config: &Config, head: &Head, inventory: &Inventory) -> Self {
        Self {
            schema: SELECTOR_SCHEMA.to_owned(),
            config: *config,
            head: head.clone(),
            inventory: inventory.pin.clone(),
            files: inventory.entries.len(),
        }
    }

    pub(super) fn write(&self, path: &Path) -> Result<(), String> {
        let raw = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        fs::write(path, raw).map_err(|e| format!("write selector {}: {e}", path.display()))
    }
}

enum SelectorRead {
    Missing,
    Bytes(Vec<u8>),
}

fn read_selector(path: &Path) -> Result<SelectorRead, String> {
    match fs::read(path) {
        Ok(raw) => Ok(SelectorRead::Bytes(raw)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(SelectorRead::Missing),
        Err(error) => Err(format!("read selector {}: {error}", path.display())),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SelectorStatus {
    Exact,
    Missing,
    WrongGeneration { found: u64, want: u64 },
    WrongBinding(&'static str),
}

fn classify_selector(read: SelectorRead, expected_selector: &Selector) -> SelectorStatus {
    let raw = match read {
        SelectorRead::Missing => return SelectorStatus::Missing,
        SelectorRead::Bytes(raw) => raw,
    };
    let parsed: Selector = match serde_json::from_slice(&raw) {
        Ok(parsed) => parsed,
        Err(_) => return SelectorStatus::WrongBinding("malformed selector"),
    };
    if parsed == *expected_selector {
        return SelectorStatus::Exact;
    }
    if parsed.schema != expected_selector.schema {
        return SelectorStatus::WrongBinding("selector schema");
    }
    if parsed.config.generation != expected_selector.config.generation {
        return SelectorStatus::WrongGeneration {
            found: parsed.config.generation,
            want: expected_selector.config.generation,
        };
    }
    if parsed.config != expected_selector.config {
        return SelectorStatus::WrongBinding("selector config/domain");
    }
    if parsed.head != expected_selector.head {
        return SelectorStatus::WrongBinding("selector head");
    }
    if parsed.inventory != expected_selector.inventory {
        return SelectorStatus::WrongBinding("selector inventory");
    }
    if parsed.files != expected_selector.files {
        return SelectorStatus::WrongBinding("selector file count");
    }
    SelectorStatus::WrongBinding("selector fields")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SideState {
    Complete,
    Unusable(String),
}

#[derive(Debug, Clone)]
pub(super) struct HandoffReport {
    pub(super) source: SideState,
    pub(super) destination: SideState,
    pub(super) copy_complete: bool,
    pub(super) selector: SelectorStatus,
    pub(super) publication_verified: bool,
    pub(super) both_lost: bool,
}

impl HandoffReport {
    pub(super) fn source_usable(&self) -> bool {
        matches!(self.source, SideState::Complete)
    }

    pub(super) fn destination_usable(&self) -> bool {
        matches!(self.destination, SideState::Complete)
    }
}

pub(super) fn inspect_handoff(
    source: &Path,
    destination: &Path,
    selector_path: &Path,
    expected: &Expected,
) -> Result<HandoffReport, String> {
    let source = match Inventory::capture(source) {
        Ok(inventory) if inventory == expected.inventory => SideState::Complete,
        Ok(_) => SideState::Unusable("source inventory differs from retained pin".into()),
        Err(error) => SideState::Unusable(error),
    };
    let destination_inventory = Inventory::capture(destination);
    let copy_complete =
        matches!(&destination_inventory, Ok(inventory) if *inventory == expected.inventory);
    let selector = classify_selector(read_selector(selector_path)?, &expected.selector);
    let publication_verified = copy_complete && selector == SelectorStatus::Exact;
    let destination = if publication_verified {
        SideState::Complete
    } else if copy_complete {
        SideState::Unusable(format!("copy complete but selector is {selector:?}"))
    } else {
        SideState::Unusable(match destination_inventory {
            Ok(_) => "destination inventory differs from retained pin".into(),
            Err(error) => error,
        })
    };
    let both_lost = source != SideState::Complete && destination != SideState::Complete;
    Ok(HandoffReport {
        source,
        destination,
        copy_complete,
        selector,
        publication_verified,
        both_lost,
    })
}

pub(super) fn retire_last_source(report: &HandoffReport) -> Result<(), String> {
    if !report.publication_verified {
        return Err(format!(
            "last source retirement refused (copy_complete={}, selector={:?})",
            report.copy_complete, report.selector
        ));
    }
    Ok(())
}

pub(super) fn refuse_loss_of_both(report: &HandoffReport) -> Result<(), String> {
    if report.both_lost {
        return Err(format!(
            "loss of both copies refused (source={:?}, destination={:?})",
            report.source, report.destination
        ));
    }
    Ok(())
}
