//! Offline, streaming backup, verification and restore of a QoreDB store root.
//!
//! A package is a fresh directory with exactly `manifest.json` and `store.qdb`.
//! The payload is copied through a bounded buffer while SHA-256 is computed, then
//! the manifest is written last. Restore stages a copy, checks it against the
//! manifest and inspects it read-only before atomic no-replace publication.
//!
//! A store whose older sealed ranges were moved into an external tier directory
//! is backed up through a private staging payload inside the new package: the
//! closed catalog is copied there, hydrated against the explicit tier directory
//! and only then synced, hashed and published. The package never refers to the
//! tier, so verify and restore need no tier directory and always produce one
//! portable file. A catalog that has not been routed externally is copied
//! byte for byte, even when a tier directory is supplied.
//!
//! Trust model: the store root, tier directory, package and destination parent
//! are used only by cooperating operators during the operation. The tool does not
//! defend against a hostile process with write access to those parent
//! directories, and it is not disaster recovery, an activation fence, or proof
//! of data authenticity.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{Error, Result, STORE_FILE, StoreInfo};

mod external;
mod io;
#[cfg(test)]
mod stillwater;
use io::{
    PinnedStore, create_fresh_dir, create_staging_dir, decode_hex, encode_hex, ensure,
    ensure_only_entries, ensure_outside, ensure_real_dir, open_read_only, parent_dir,
    publish_no_replace, read_bounded, stream, sync_dir,
};

pub const PACKAGE_FORMAT: &str = "qoredb-backup";
pub const PACKAGE_VERSION: u32 = 1;
pub const MANIFEST_FILE: &str = "manifest.json";
/// Physical byte budget for one local package, independent of logical capacity.
pub const DEFAULT_MAX_BYTES: u64 = 16 * 1024 * 1024 * 1024 * 1024;

const MANIFEST_MAX_BYTES: u64 = 64 * 1024;

/// Bounds applied to the copied formatted byte stream.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BackupOptions {
    /// Maximum physical stream bytes processed in one call. Must be non-zero.
    pub max_bytes: u64,
}

impl Default for BackupOptions {
    fn default() -> Self {
        Self {
            max_bytes: DEFAULT_MAX_BYTES,
        }
    }
}

/// Serializable result of a backup, verification or restore.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub store: StoreInfo,
    /// Length of the copied formatted byte stream, including sparse zero bytes.
    /// This is not block allocation or device-level traffic.
    pub physical_bytes: u64,
    pub sha256: String,
}

pub type BackupReport = Report;
pub type VerifyReport = Report;
pub type RestoreReport = Report;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    version: u32,
    store: StoreInfo,
    file: ManifestFile,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFile {
    name: String,
    physical_bytes: u64,
    sha256: String,
}

/// Copy a closed store root into a fresh backup package.
/// A pinned read-only lock excludes the default writable handle for the whole copy.
pub fn backup(source: &Path, destination: &Path, options: BackupOptions) -> Result<BackupReport> {
    backup_bound(source, destination, options, None)
}

/// Pack external ranges into a portable backup. Bound both source and result.
pub fn backup_bound(
    source: &Path,
    destination: &Path,
    options: BackupOptions,
    tier_dir: Option<&Path>,
) -> Result<BackupReport> {
    backup_from(
        source,
        destination,
        options,
        tier_dir.map(crate::tier::Source::Directory),
    )
}

pub fn backup_pool(
    source: &Path,
    destination: &Path,
    options: BackupOptions,
    pool: &Path,
) -> Result<BackupReport> {
    backup_from(
        source,
        destination,
        options,
        Some(crate::tier::Source::Pool(pool)),
    )
}

pub fn backup_code(
    source: &Path,
    destination: &Path,
    options: BackupOptions,
    code: &Path,
) -> Result<BackupReport> {
    backup_from(
        source,
        destination,
        options,
        Some(crate::tier::Source::Code(code)),
    )
}

fn backup_from(
    source: &Path,
    destination: &Path,
    options: BackupOptions,
    binding: Option<crate::tier::Source<'_>>,
) -> Result<BackupReport> {
    check_cap(options.max_bytes)?;
    ensure_real_dir(source)?;
    ensure_outside(source, destination, "destination inside store")?;
    let tier = match binding {
        None => None,
        Some(dir) => Some(attach_tier(source, dir, destination)?),
    };
    ensure_only_entries(source, &[STORE_FILE])?;
    let source_path = source.join(STORE_FILE);
    let pinned = PinnedStore::open(&source_path)?;
    let length = pinned.len()?;
    ensure(length != 0, Error::Corrupt("empty store"))?;
    ensure(length <= options.max_bytes, Error::Limit("over cap"))?;

    let locked = open_read_only(&pinned)?;
    let bound = external::classify(&locked, tier.as_ref(), length, options.max_bytes)?;
    create_fresh_dir(destination)?;
    let result = match bound {
        external::Bound::Local(info) => {
            write_package(destination, &pinned, info, options.max_bytes)
        }
        external::Bound::External { tier, info } => {
            external::write_package(destination, &pinned, &tier, info, options.max_bytes)
        }
    };
    if result.is_err() {
        let _ = fs::remove_dir_all(destination);
    }
    drop(locked);
    result
}

fn attach_tier(
    source: &Path,
    binding: crate::tier::Source<'_>,
    destination: &Path,
) -> Result<crate::tier::Tier> {
    ensure_real_dir(binding.path())?;
    ensure_outside(
        binding.path(),
        destination,
        "destination inside tier directory",
    )?;
    binding.attach(source)
}

/// Verify a package's layout, declared checksum, physical size and committed store info.
pub fn verify(package: &Path, options: BackupOptions) -> Result<VerifyReport> {
    check_cap(options.max_bytes)?;
    let (manifest, store_path) = read_package(package)?;
    ensure(
        manifest.file.physical_bytes <= options.max_bytes,
        Error::Limit("package over cap"),
    )?;

    let pinned = PinnedStore::open(&store_path)?;
    let locked = open_read_only(&pinned)?;
    let (physical_bytes, digest) = stream(pinned.file(), options.max_bytes, None)?;
    ensure(
        physical_bytes == manifest.file.physical_bytes,
        Error::Corrupt("size mismatch"),
    )?;
    let expected = decode_hex(&manifest.file.sha256)?;
    ensure(digest == expected, Error::Corrupt("checksum mismatch"))?;
    // A package never carries external references: a local inspect refuses one.
    let info = crate::inspect(&locked)?;
    ensure(
        info == manifest.store,
        Error::Corrupt("store info mismatch"),
    )?;
    Ok(Report {
        store: info,
        physical_bytes,
        sha256: encode_hex(&digest),
    })
}

/// Restore a verified package into a destination directory that must not exist.
/// The staged store is checksum-checked and inspected read-only before publication.
pub fn restore(
    package: &Path,
    destination: &Path,
    options: BackupOptions,
) -> Result<RestoreReport> {
    check_cap(options.max_bytes)?;
    let (manifest, package_store) = read_package(package)?;
    ensure(
        manifest.file.physical_bytes <= options.max_bytes,
        Error::Limit("package over cap"),
    )?;
    ensure_outside(package, destination, "destination inside package")?;
    let destination_name = destination
        .file_name()
        .ok_or(Error::Invalid("restore destination must have a file name"))?;
    match fs::symlink_metadata(destination) {
        Ok(_) => return Err(Error::Invalid("restore destination already exists")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let parent = parent_dir(destination);
    ensure_real_dir(parent)?;

    let pinned = PinnedStore::open(&package_store)?;
    let locked = open_read_only(&pinned)?;
    let staging = create_staging_dir(parent, destination_name)?;
    let result = restore_into(&staging, destination, &pinned, &manifest, options.max_bytes);
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    drop(locked);
    result
}

fn write_package(
    destination: &Path,
    source: &PinnedStore,
    info: StoreInfo,
    max_bytes: u64,
) -> Result<BackupReport> {
    let partial = destination.join(format!("{STORE_FILE}.partial"));
    let payload = destination.join(STORE_FILE);
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&partial)?;
    let (physical_bytes, digest) = stream(source.file(), max_bytes, Some(&mut output))?;
    output.sync_all()?;
    drop(output);

    fs::rename(&partial, &payload)?;
    sync_dir(destination)?;

    let sha256 = encode_hex(&digest);
    publish_manifest(destination, info, physical_bytes, sha256.clone())?;
    Ok(Report {
        store: info,
        physical_bytes,
        sha256,
    })
}

/// Write and sync the manifest last, after the payload is durable.
fn publish_manifest(
    destination: &Path,
    info: StoreInfo,
    physical_bytes: u64,
    sha256: String,
) -> Result<()> {
    let manifest = Manifest {
        format: PACKAGE_FORMAT.to_owned(),
        version: PACKAGE_VERSION,
        store: info,
        file: ManifestFile {
            name: STORE_FILE.to_owned(),
            physical_bytes,
            sha256,
        },
    };
    let bytes = serde_json::to_vec(&manifest)
        .map_err(|error| Error::Storage(format!("manifest encoding failed: {error}")))?;
    let manifest_partial = destination.join(format!("{MANIFEST_FILE}.partial"));
    let mut manifest_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&manifest_partial)?;
    manifest_file.write_all(&bytes)?;
    manifest_file.sync_all()?;
    drop(manifest_file);

    fs::rename(&manifest_partial, destination.join(MANIFEST_FILE))?;
    sync_dir(destination)?;
    Ok(())
}

fn restore_into(
    staging: &Path,
    destination: &Path,
    package_store: &PinnedStore,
    manifest: &Manifest,
    max_bytes: u64,
) -> Result<RestoreReport> {
    let partial = staging.join(format!("{STORE_FILE}.partial"));
    let payload = staging.join(STORE_FILE);
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&partial)?;
    let (physical_bytes, digest) = stream(package_store.file(), max_bytes, Some(&mut output))?;
    #[cfg(test)]
    io::progress::receiver_boundary();
    output.sync_all()?;
    #[cfg(test)]
    io::progress::receiver_boundary();
    drop(output);

    ensure(
        physical_bytes == manifest.file.physical_bytes,
        Error::Corrupt("size mismatch"),
    )?;
    let expected = decode_hex(&manifest.file.sha256)?;
    ensure(digest == expected, Error::Corrupt("checksum mismatch"))?;

    fs::rename(&partial, &payload)?;
    sync_dir(staging)?;

    let staged_pin = PinnedStore::open(&payload)?;
    let staged = open_read_only(&staged_pin)?;
    // A restored store is re-internalized: a local inspect refuses an
    // externally bound or otherwise incompatible layout.
    let info = crate::inspect(&staged)?;
    ensure(
        info == manifest.store,
        Error::Corrupt("store info mismatch"),
    )?;
    drop(staged);
    drop(staged_pin);

    match fs::symlink_metadata(destination) {
        Ok(_) => return Err(Error::Invalid("restore destination already exists")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    #[cfg(test)]
    io::progress::receiver_boundary();
    publish_no_replace(staging, destination)?;
    if let Err(error) = sync_dir(parent_dir(destination)) {
        return Err(Error::Storage(format!(
            "restored store is published at {} but the parent directory sync failed: {error}",
            destination.display()
        )));
    }
    #[cfg(test)]
    io::progress::receiver_boundary();
    Ok(Report {
        store: info,
        physical_bytes,
        sha256: encode_hex(&digest),
    })
}

fn read_package(package: &Path) -> Result<(Manifest, std::path::PathBuf)> {
    ensure_real_dir(package)?;
    ensure_only_entries(package, &[MANIFEST_FILE, STORE_FILE])?;
    let store_path = package.join(STORE_FILE);
    let bytes = read_bounded(&package.join(MANIFEST_FILE), MANIFEST_MAX_BYTES)?;
    let manifest: Manifest = serde_json::from_slice(&bytes)
        .map_err(|_| Error::Corrupt("backup manifest is not valid JSON"))?;
    ensure(
        manifest.format == PACKAGE_FORMAT,
        Error::Unsupported("format"),
    )?;
    ensure(
        manifest.version == PACKAGE_VERSION,
        Error::Unsupported("version"),
    )?;
    ensure(
        manifest.file.name == STORE_FILE,
        Error::Invalid("payload name"),
    )?;
    ensure(
        manifest.file.physical_bytes != 0,
        Error::Corrupt("empty payload"),
    )?;
    decode_hex(&manifest.file.sha256)?;
    Ok((manifest, store_path))
}

fn check_cap(max_bytes: u64) -> Result<()> {
    ensure(max_bytes != 0, Error::Invalid("byte cap must be positive"))?;
    Ok(())
}
