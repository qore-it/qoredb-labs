//! Reassemble a portable store in the package, never in the source.

use std::fs::{self, OpenOptions};
use std::path::Path;

use redb::ReadableDatabase;

use crate::{Error, Result, StoreInfo};

use super::io::{
    PinnedStore, copy_capped, encode_hex, ensure, open_read_only, stream, sync_dir, sync_file,
};
use super::{Report, STORE_FILE, publish_manifest};

pub(super) enum Bound {
    Local(StoreInfo),
    External {
        tier: crate::tier::Tier,
        info: StoreInfo,
    },
}

pub(super) fn classify(
    db: &impl ReadableDatabase,
    tier: Option<&crate::tier::Tier>,
    catalog_bytes: u64,
    max_bytes: u64,
) -> Result<Bound> {
    let Some(tier) = tier else {
        return crate::inspect(db).map(Bound::Local);
    };
    let content = crate::partition::tier_info(db)?;
    if content.partitions == 0 {
        return crate::inspect(db).map(Bound::Local);
    }
    let declared = catalog_bytes
        .checked_add(content.file_bytes)
        .ok_or(Error::Limit("declared byte count overflow"))?;
    ensure(
        declared <= max_bytes,
        Error::Limit("external store over cap"),
    )?;
    Ok(Bound::External {
        tier: tier.clone(),
        info: crate::schema::inspect_bound(db, Some(tier))?,
    })
}

/// Copy the closed catalog into the package payload, hydrate the external
/// ranges there and publish the manifest with the hydrated file's hash.
pub(super) fn write_package(
    destination: &Path,
    source: &PinnedStore,
    tier: &crate::tier::Tier,
    info: StoreInfo,
    max_bytes: u64,
) -> Result<Report> {
    let partial = destination.join(format!("{STORE_FILE}.partial"));
    let payload = destination.join(STORE_FILE);

    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&partial)?;
    copy_capped(source.file(), max_bytes, &mut output)?;
    output.sync_all()?;
    drop(output);

    crate::partition::hydrate(&partial, tier, info, max_bytes)?;
    sync_file(&partial)?;

    fs::rename(&partial, &payload)?;
    sync_dir(destination)?;

    let pinned = PinnedStore::open(&payload)?;
    let locked = open_read_only(&pinned)?;
    let hydrated = crate::inspect(&locked)?;
    ensure(
        hydrated == info,
        Error::Corrupt("hydrated store info mismatch"),
    )?;
    let content = crate::partition::tier_info(&locked)?;
    ensure(
        content.partitions == 0 && content.file_bytes == 0,
        Error::Corrupt("hydrated payload still refers to external ranges"),
    )?;
    let (physical_bytes, digest) = stream(pinned.file(), max_bytes, None)?;
    drop(locked);
    drop(pinned);

    let sha256 = encode_hex(&digest);
    publish_manifest(destination, info, physical_bytes, sha256.clone())?;
    Ok(Report {
        store: info,
        physical_bytes,
        sha256,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::{BackupOptions, backup_bound, restore, verify};
    use crate::partition::{Batch, Transfer};
    use crate::{CommitRequest, Mutation, Operation, Selector, Store, StoreOptions};
    use std::fs;

    const STORE: &str = crate::STORE_FILE;

    fn request(id: &str, entity: &str, payload: &str) -> CommitRequest {
        CommitRequest {
            request_id: id.to_owned(),
            mutations: vec![Mutation {
                entity: entity.to_owned(),
                event_time: None,
                operation: Operation::Put {
                    payload: payload.to_owned(),
                },
            }],
        }
    }

    fn names(path: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(path)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn an_external_store_becomes_one_portable_file_and_restores_without_a_tier() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("source");
        let tier_dir = temp.path().join("tier");
        fs::create_dir(&tier_dir).unwrap();

        let mut store = Store::create(&root, StoreOptions::default()).unwrap();
        for i in 0..8u64 {
            let entity = format!("doc/{}", i % 4);
            store
                .commit(&request(&format!("w{i}"), &entity, &format!("body {i}")))
                .unwrap();
        }
        while let Some(batch) = Batch::prepare(&store, 4, 0).unwrap() {
            batch.install(&mut store).unwrap();
        }
        let info = store.info().unwrap();
        let partitions = store.partitions().unwrap();
        assert_eq!(partitions.through, 8);
        assert_eq!(partitions.hot_rows, 0);
        assert_eq!(partitions.partitions, 2);
        drop(store);

        let mut store = Store::open_bound(&root, StoreOptions::default(), Some(&tier_dir)).unwrap();
        let mut moved = 0;
        while let Some(transfer) = Transfer::prepare(&store).unwrap() {
            transfer.install(&mut store).unwrap();
            moved += 1;
            assert!(
                moved <= partitions.partitions,
                "tier transfer did not converge"
            );
        }
        let external = store.tier().unwrap();
        assert_eq!(external.through, 8);
        assert_eq!(external.partitions, partitions.partitions);
        assert!(external.file_bytes > 0);
        assert_eq!(store.info().unwrap(), info);
        drop(store);
        assert!(
            Store::open(&root, StoreOptions::default()).is_err(),
            "the source must be externally bound before this backup"
        );

        let catalog = fs::metadata(root.join(STORE)).unwrap().len();
        let catalog_bytes = fs::read(root.join(STORE)).unwrap();
        let tier_names = names(&tier_dir);

        let package = temp.path().join("package");
        let cap = BackupOptions {
            max_bytes: catalog + external.file_bytes - 1,
        };
        assert!(matches!(
            backup_bound(&root, &package, cap, Some(&tier_dir)),
            Err(Error::Limit(_))
        ));
        assert!(!package.exists());
        let report =
            backup_bound(&root, &package, BackupOptions::default(), Some(&tier_dir)).unwrap();
        assert_eq!(report.store, info);
        assert_eq!(
            report.physical_bytes,
            fs::metadata(package.join(STORE)).unwrap().len()
        );
        assert_ne!(fs::read(package.join(STORE)).unwrap(), catalog_bytes);
        assert_eq!(
            names(&package),
            vec!["manifest.json".to_owned(), STORE.to_owned()]
        );
        assert_eq!(fs::read(root.join(STORE)).unwrap(), catalog_bytes);
        assert_eq!(names(&tier_dir), tier_names, "the tier directory changed");

        let verified = verify(&package, BackupOptions::default()).unwrap();
        assert_eq!(verified.store, info);
        assert_eq!(verified.physical_bytes, report.physical_bytes);

        let restored = temp.path().join("restored");
        let report = restore(&package, &restored, BackupOptions::default()).unwrap();
        assert_eq!(report.store, info);
        let reopened = Store::open(&restored, StoreOptions::default()).unwrap();
        assert_eq!(reopened.info().unwrap(), info);
        let restored_partitions = reopened.partitions().unwrap();
        assert_eq!(restored_partitions, partitions);
        for seq in 1..=info.head {
            let cut = reopened.pin(Some(seq)).unwrap();
            let entity = format!("doc/{}", (seq - 1) % 4);
            let version = reopened
                .point(cut, &entity, Selector::Latest)
                .unwrap()
                .unwrap_or_else(|| panic!("missing {entity} at cut {seq}"));
            assert_eq!(
                version.operation.payload(),
                Some(format!("body {}", seq - 1).as_str())
            );
        }
        drop(reopened);

        let database = crate::builder(StoreOptions::default())
            .unwrap()
            .open_read_only(restored.join(STORE))
            .unwrap();
        let read = database.begin_read().unwrap();
        let marker = read
            .open_table(crate::schema::METADATA)
            .unwrap()
            .get(crate::schema::LAYOUT_KEY)
            .unwrap()
            .expect("layout marker");
        assert!(
            marker.value().starts_with(b"QPR1"),
            "an operator without tier support must still open the restored layout"
        );
    }
}
