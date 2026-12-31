use super::super::CACHE;
use super::fixture::full_feed;
use super::wire::{
    BaseBinding, Body, Entry, Refusal, TerminalBinding, TipFile, feed_digest, load_suffix,
    validate_base,
};
use crate::Store;
use crate::backup::{BackupOptions, Report, restore, verify};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ReplayStats {
    pub checked: usize,
    pub replay_actions: usize,
    pub idempotent_rechecks: usize,
    pub retry_checks: usize,
}

fn staging_for(destination: &Path) -> Result<PathBuf, Refusal> {
    let parent = destination.parent().ok_or(Refusal::Io)?;
    let name = destination.file_name().ok_or(Refusal::Io)?;
    Ok(parent.join(format!(".{}.staging", name.to_string_lossy())))
}

pub fn recover(
    base_package: &Path,
    base_report: &Report,
    suffix_dir: &Path,
    base: &BaseBinding,
    destination: &Path,
    interrupt_after: Option<usize>,
) -> Result<(ReplayStats, TipFile), Refusal> {
    validate_base(base_report, base)?;
    let actual =
        verify(base_package, BackupOptions::default()).map_err(|_| Refusal::BaseBinding)?;
    if actual != *base_report {
        return Err(Refusal::BaseBinding);
    }
    let (_, entries, tip) = load_suffix(suffix_dir, base)?;
    if destination.exists() {
        return Err(Refusal::DestinationExists);
    }
    let staging = staging_for(destination)?;
    if staging.exists() {
        return Err(Refusal::DestinationExists);
    }
    let restored =
        restore(base_package, &staging, BackupOptions::default()).map_err(|_| Refusal::Io)?;
    if restored.store != base.info
        || restored.sha256 != base.package_sha256
        || restored.physical_bytes != base.package_physical_bytes
    {
        let _ = fs::remove_dir_all(&staging);
        return Err(Refusal::BaseBinding);
    }
    let stats = match replay_staged(&staging, &entries, base, &tip, interrupt_after) {
        Ok(stats) => stats,
        Err(refusal) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(refusal);
        }
    };
    if fs::rename(&staging, destination).is_err() {
        let _ = fs::remove_dir_all(&staging);
        return Err(Refusal::Activation);
    }
    Ok((stats, tip))
}

fn replay_staged(
    staging: &Path,
    entries: &[Entry],
    base: &BaseBinding,
    tip: &TipFile,
    interrupt_after: Option<usize>,
) -> Result<ReplayStats, Refusal> {
    let mut store = Store::open(staging, CACHE).map_err(|_| Refusal::Io)?;
    if store.info().map_err(|_| Refusal::Io)? != base.info
        || store.pin(None).map_err(|_| Refusal::Io)? != base.cut
    {
        return Err(Refusal::BaseBinding);
    }
    let mut stats = ReplayStats::default();
    let mut index = 0usize;
    let mut restarted = false;
    let mut restart_at = 0usize;
    while index < entries.len() {
        if !restarted && interrupt_after == Some(index) {
            drop(store);
            store = Store::open(staging, CACHE).map_err(|_| Refusal::Io)?;
            restarted = true;
            restart_at = index;
            index = 0;
            continue;
        }
        let entry = &entries[index];
        match &entry.body {
            Body::Decision(decision) => {
                let actual = store
                    .transact(decision.base, &decision.request)
                    .map_err(|_| Refusal::Outcome(index))?;
                stats.replay_actions += 1;
                if actual != decision.outcome {
                    return Err(Refusal::Outcome(index));
                }
                if store
                    .outcome(&decision.request.request_id)
                    .map_err(|_| Refusal::Io)?
                    .as_ref()
                    != Some(&decision.outcome)
                {
                    return Err(Refusal::Lookup(index));
                }
            }
            Body::Ack(ack) => {
                let status = store
                    .subscriber(&ack.consumer)
                    .and_then(|sub| sub.ack(&ack.token))
                    .map_err(|_| Refusal::Consumer)?;
                stats.replay_actions += 1;
                if status.acknowledged != ack.acknowledged {
                    return Err(Refusal::Consumer);
                }
            }
        }
        stats.checked += 1;
        if restarted && index < restart_at {
            stats.idempotent_rechecks += 1;
        }
        index += 1;
    }
    drop(store);
    let mut store = Store::open(staging, CACHE).map_err(|_| Refusal::Io)?;
    check_terminal(&store, entries, &tip.terminal)?;
    for (pos, entry) in entries.iter().enumerate() {
        match &entry.body {
            Body::Decision(decision) => {
                let actual = store
                    .transact(decision.base, &decision.request)
                    .map_err(|_| Refusal::Outcome(pos))?;
                stats.retry_checks += 1;
                if actual != decision.outcome {
                    return Err(Refusal::Outcome(pos));
                }
                if store
                    .outcome(&decision.request.request_id)
                    .map_err(|_| Refusal::Io)?
                    .as_ref()
                    != Some(&decision.outcome)
                {
                    return Err(Refusal::Lookup(pos));
                }
            }
            Body::Ack(ack) => {
                let status = store
                    .subscriber(&ack.consumer)
                    .and_then(|sub| sub.ack(&ack.token))
                    .map_err(|_| Refusal::Consumer)?;
                stats.retry_checks += 1;
                if status.acknowledged != ack.acknowledged {
                    return Err(Refusal::Consumer);
                }
            }
        }
    }
    check_terminal(&store, entries, &tip.terminal)?;
    Ok(stats)
}

fn check_terminal(
    store: &Store,
    entries: &[Entry],
    terminal: &TerminalBinding,
) -> Result<(), Refusal> {
    if store.info().map_err(|_| Refusal::Io)? != terminal.terminal_info {
        return Err(Refusal::TerminalInfo);
    }
    let feed = full_feed(store);
    if feed_digest(&feed) != terminal.feed_sha256 {
        return Err(Refusal::FeedDigest);
    }
    let status = store
        .subscriber(&terminal.consumer)
        .and_then(|sub| sub.status())
        .map_err(|_| Refusal::Consumer)?;
    if status.acknowledged != terminal.consumer_acknowledged {
        return Err(Refusal::Consumer);
    }
    for (pos, entry) in entries.iter().enumerate() {
        if let Body::Decision(decision) = &entry.body
            && store
                .outcome(&decision.request.request_id)
                .map_err(|_| Refusal::Io)?
                .as_ref()
                != Some(&decision.outcome)
        {
            return Err(Refusal::Lookup(pos));
        }
    }
    Ok(())
}
