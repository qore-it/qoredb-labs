use super::super::{CACHE, Snapshot};
use super::fixture::{Seeded, put, request, seed};
use super::wire::{
    BaseBinding, Body, Decision, Entry, RECORDS_FILE, Refusal, TIP_FILE, TipFile, encode_entries,
    intent_digest, sha256_hex, tip_bytes,
};
use crate::backup::{BackupOptions, Report, restore, verify};
use crate::{Error, Result, Store, TransactionStatus};
use std::fs;
use std::path::{Path, PathBuf};

pub struct BaseFixture {
    pub package: PathBuf,
    pub report: Report,
    pub binding: BaseBinding,
    pub seeded: Seeded,
}

pub fn refusal_error(error: Refusal) -> Error {
    Error::Storage(format!("lifeline refusal: {error:?}"))
}

pub fn protected_base(root: &Path, name: &str) -> Result<(Store, BaseFixture)> {
    let source = root.join(format!("{name}-source"));
    let package = root.join(format!("{name}-base"));
    let mut store = Store::create(&source, CACHE)?;
    let seeded = seed(&mut store)?;
    let info = seeded.info;
    let cut = seeded.cut;
    let snapshot = Snapshot::pin(&store)?;
    let (report, _work) = snapshot.package(&package, BackupOptions::default(), || Ok(()))?;
    let verified = verify(&package, BackupOptions::default())?;
    assert_eq!(verified, report);
    assert_eq!(report.store, info);
    let binding = BaseBinding {
        cut,
        info,
        package_sha256: report.sha256.clone(),
        package_physical_bytes: report.physical_bytes,
    };
    Ok((
        store,
        BaseFixture {
            package,
            report,
            binding,
            seeded,
        },
    ))
}

pub fn restored_source(base: &BaseFixture, path: &Path) -> Result<Store> {
    let restored = restore(&base.package, path, BackupOptions::default())?;
    assert_eq!(restored.store, base.binding.info);
    assert_eq!(restored.sha256, base.binding.package_sha256);
    assert_eq!(restored.physical_bytes, base.binding.package_physical_bytes);
    Store::open(path, CACHE)
}

pub fn delete_source(store: Store, path: &Path) -> Result<()> {
    drop(store);
    fs::remove_dir_all(path)?;
    Ok(())
}

pub fn assert_inactive(parent: &Path, destination: &Path) {
    assert!(
        !destination.exists(),
        "destination exposed: {}",
        destination.display()
    );
    let name = destination.file_name().unwrap().to_string_lossy();
    let staging = parent.join(format!(".{name}.staging"));
    assert!(
        !staging.exists(),
        "staging left behind: {}",
        staging.display()
    );
    let leftovers = fs::read_dir(parent)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".staging") || name.contains("qoredb-restore"))
        .collect::<Vec<_>>();
    assert!(leftovers.is_empty(), "leftover staging: {leftovers:?}");
}

pub fn write_suffix_dir(dir: &Path, records: Option<&[u8]>, tip: Option<&TipFile>) -> Result<()> {
    fs::create_dir_all(dir)?;
    if let Some(bytes) = records {
        fs::write(dir.join(RECORDS_FILE), bytes)?;
    }
    if let Some(tip) = tip {
        fs::write(dir.join(TIP_FILE), tip_bytes(tip)?)?;
    }
    Ok(())
}

pub fn retip(original: &TipFile, entries: &[Entry]) -> TipFile {
    let encoded = encode_entries(entries);
    let mut tip = original.clone();
    tip.terminal.record_count = entries.len();
    tip.terminal.encoded_bytes = encoded.len();
    tip.terminal.inventory_sha256 = sha256_hex(&encoded);
    tip
}

pub fn foreign_entry(root: &Path, index: u64) -> Result<Entry> {
    let path = root.join("foreign-source");
    let mut foreign = Store::create(&path, CACHE)?;
    let first = foreign.pin(None)?;
    let _ = foreign.transact(first, &request("foreign-seed", vec![put("q", "seed", 1)]))?;
    let base = foreign.pin(None)?;
    let req = request("foreign-decision", vec![put("q", "foreign", 2)]);
    let outcome = foreign.transact(base, &req)?;
    assert_eq!(outcome.status, TransactionStatus::Committed);
    drop(foreign);
    Ok(Entry {
        index,
        store_id: base.store_id,
        body: Body::Decision(Decision {
            base,
            intent: intent_digest(base, &req),
            request: req,
            outcome,
        }),
    })
}
