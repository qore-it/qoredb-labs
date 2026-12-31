use std::fs;
use std::path::{Path, PathBuf};

use qoredb::backup::{BackupOptions, Report, restore};
use qoredb::{Store, StoreOptions};

use super::fixture::{
    BaseBinding, TerminalBinding, feed_digest, full_feed, intent_digest, sha256_hex,
};
use super::wire::{DecisionRecord, encode_journal};

#[derive(Debug, Eq, PartialEq)]
pub enum Refusal {
    BaseBinding,
    Inventory,
    ForeignBase,
    Intent,
    MissingDestinationName,
    DestinationExists,
    Io(String),
    Outcome { index: usize },
    Lookup { index: usize },
    TerminalInfo,
    FeedDigest,
    Activation,
}

fn io(error: impl std::fmt::Display) -> Refusal {
    Refusal::Io(error.to_string())
}

fn validate_inventory(
    records: &[DecisionRecord],
    base: &BaseBinding,
    terminal: &TerminalBinding,
    report: &Report,
) -> Result<(), Refusal> {
    if report.store != base.info
        || report.sha256 != base.package_sha256
        || report.physical_bytes != base.package_physical_bytes
    {
        return Err(Refusal::BaseBinding);
    }
    if base.cut.store_id != base.info.store_id || base.cut.sequence != base.info.head {
        return Err(Refusal::BaseBinding);
    }
    let encoded = encode_journal(records);
    if records.len() != terminal.record_count
        || encoded.len() != terminal.encoded_bytes
        || sha256_hex(&encoded) != terminal.inventory_sha256
        || records.is_empty()
    {
        return Err(Refusal::Inventory);
    }
    for record in records {
        if record.base.store_id != base.cut.store_id {
            return Err(Refusal::ForeignBase);
        }
        if record.base.sequence < base.cut.sequence
            || record.base.sequence > terminal.terminal_info.head
        {
            return Err(Refusal::ForeignBase);
        }
        if record.outcome.store_id != base.cut.store_id
            || record.outcome.request_id != record.request.request_id
            || record.outcome.base != Some(record.base.sequence)
        {
            return Err(Refusal::Inventory);
        }
        if record.intent != intent_digest(record.base, &record.request) {
            return Err(Refusal::Intent);
        }
    }
    Ok(())
}

fn staging_for(destination: &Path) -> Result<PathBuf, Refusal> {
    let parent = destination
        .parent()
        .ok_or(Refusal::MissingDestinationName)?;
    let name = destination
        .file_name()
        .ok_or(Refusal::MissingDestinationName)?
        .to_string_lossy();
    Ok(parent.join(format!(".{name}.staging")))
}

/// Replays the complete ordered inventory into a fresh restore. Everything is
/// pre-checked before a restore starts; the staging destination is published
/// under `destination` only after every outcome and terminal check passes.
/// Publication is a controlled single-process rename, not a release activation fence.
pub fn replay_journal(
    package: &Path,
    report: &Report,
    destination: &Path,
    records: &[DecisionRecord],
    base: &BaseBinding,
    terminal: &TerminalBinding,
    interrupt_after: Option<usize>,
) -> Result<usize, Refusal> {
    validate_inventory(records, base, terminal, report)?;
    if destination.exists() {
        return Err(Refusal::DestinationExists);
    }
    let staging = staging_for(destination)?;
    if staging.exists() {
        return Err(Refusal::DestinationExists);
    }
    let restored = restore(package, &staging, BackupOptions::default()).map_err(io)?;
    if restored.store != base.info
        || restored.sha256 != base.package_sha256
        || restored.physical_bytes != base.package_physical_bytes
    {
        let _ = fs::remove_dir_all(&staging);
        return Err(Refusal::BaseBinding);
    }
    match replay_in_store(&staging, records, base, terminal, interrupt_after) {
        Ok(checked) => {
            if fs::rename(&staging, destination).is_err() {
                let _ = fs::remove_dir_all(&staging);
                return Err(Refusal::Activation);
            }
            Ok(checked)
        }
        Err(refusal) => {
            let _ = fs::remove_dir_all(&staging);
            Err(refusal)
        }
    }
}

fn replay_in_store(
    staging: &Path,
    records: &[DecisionRecord],
    base: &BaseBinding,
    terminal: &TerminalBinding,
    interrupt_after: Option<usize>,
) -> Result<usize, Refusal> {
    let mut store = Store::open(staging, StoreOptions::default()).map_err(io)?;
    if store.info().map_err(io)? != base.info || store.pin(None).map_err(io)? != base.cut {
        return Err(Refusal::BaseBinding);
    }
    let mut index = 0usize;
    let mut checks = 0usize;
    let mut restarted = false;
    while index < records.len() {
        if !restarted && interrupt_after == Some(index) {
            drop(store);
            store = Store::open(staging, StoreOptions::default()).map_err(io)?;
            restarted = true;
            index = 0;
            continue;
        }
        let record = &records[index];
        let actual = store
            .transact(record.base, &record.request)
            .map_err(|_| Refusal::Outcome { index })?;
        if actual != record.outcome {
            return Err(Refusal::Outcome { index });
        }
        if store
            .outcome(&record.request.request_id)
            .map_err(io)?
            .as_ref()
            != Some(&record.outcome)
        {
            return Err(Refusal::Lookup { index });
        }
        checks += 1;
        index += 1;
    }
    drop(store);

    let store = Store::open(staging, StoreOptions::default()).map_err(io)?;
    if store.info().map_err(io)? != terminal.terminal_info {
        return Err(Refusal::TerminalInfo);
    }
    let feed = full_feed(&store);
    if feed_digest(&feed) != terminal.feed_sha256 {
        return Err(Refusal::FeedDigest);
    }
    for (index, record) in records.iter().enumerate() {
        if store
            .outcome(&record.request.request_id)
            .map_err(io)?
            .as_ref()
            != Some(&record.outcome)
        {
            return Err(Refusal::Lookup { index });
        }
    }
    Ok(checks)
}
