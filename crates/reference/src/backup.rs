//! Offline backup of an inline Complete quorum. Verify against an external seal,
//! opening replicas only on disposable copies. Assumes cooperating operators.

mod check;
mod layout;
mod package;
mod scratch;
mod seal;
#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};

use qoredb::quorum::{Config, Head};

pub use layout::{MAX_BYTES, STORES};
pub use seal::{Costs, MemberSeal, SEAL_SCHEMA, Seal, StoreSeal};

use scratch::Cleanup;

/// Copy a closed quorum at `root` into a fresh package and seal it.
///
/// `config` and `head` are the trusted expectations: capture fails if the copied
/// quorum does not realise exactly them. The package is validated on a private
/// restored copy, so no evidence store is ever opened and no package store is
/// opened in place.
pub fn capture(root: &Path, config: Config, head: &Head, package: &Path) -> crate::Result<Seal> {
    let plan = layout::plan(&config)?;
    layout::ensure_real_dir(root)?;
    layout::ensure_absent(package)?;
    let parent = layout::parent_dir(package);
    layout::ensure_real_dir(parent)?;
    layout::ensure_outside(root, package)?;
    layout::check_root(root, &plan)?;

    let guard = Cleanup::create_at(package, "backup-package")?;
    let copied = package::copy(root, &plan, package)?;
    let sealed = package::seal(package, &plan, &config)?;
    if sealed.config != config {
        return Err(
            "captured configuration differs from the trusted one: stale generation, domain or placement"
                .into(),
        );
    }
    if sealed.head != *head {
        return Err(
            "captured head differs from the trusted head: stale or changed quorum state".into(),
        );
    }
    if sealed.bytes != copied {
        return Err("package bytes changed between copy and inspection".into());
    }
    guard.keep();
    Ok(sealed)
}

/// Re-derive the package read-only and compare it with the trusted seal.
///
/// Nothing inside the package is opened for writing and no entry is created
/// beside it; the package must match every sealed field, including the exact
/// digest, the audited costs and every member and store identity.
pub fn verify(package: &Path, expected: &Seal) -> crate::Result<()> {
    if expected.schema != SEAL_SCHEMA {
        return Err(format!("unsupported seal schema {:?}", expected.schema));
    }
    let plan = layout::plan(&expected.config)?;
    let actual = package::seal(package, &plan, &expected.config)?;
    if actual.sha256 != expected.sha256 {
        return Err(format!(
            "package digest {} does not match the trusted seal {}",
            actual.sha256, expected.sha256
        ));
    }
    if actual != *expected {
        return Err("package contents do not match every sealed field".into());
    }
    Ok(())
}

/// Restore a verified package into a fresh destination directory.
///
/// The destination must not exist. Every store is restored and its report must
/// equal the seal, so the published tree holds exactly the bytes verification
/// already opened and audited on a private copy. The restored tree is never
/// opened, elected or enrolled.
pub fn restore(package: &Path, expected: &Seal, root: &Path) -> crate::Result<()> {
    verify(package, expected)?;
    let plan = layout::plan(&expected.config)?;
    layout::ensure_absent(root)?;
    let parent = layout::parent_dir(root);
    layout::ensure_real_dir(parent)?;
    layout::ensure_outside(package, root)?;

    let staging = Cleanup::create(parent, "backup-stage")?;
    let restored = package::restore_tree(package, &plan, staging.path())?;
    package::expect_reports(&restored, &plan, expected)?;

    layout::ensure_absent(root)?;
    let published = staging.keep();
    io(fs::rename(&published, root))?;
    layout::sync(parent)?;
    layout::check_root(root, &plan)?;
    Ok(())
}

pub(crate) fn io<T>(result: std::io::Result<T>) -> crate::Result<T> {
    result.map_err(|error| format!("I/O: {error}"))
}

pub(crate) fn unique_dir(parent: &Path, label: &str) -> crate::Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    for _ in 0..32 {
        let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{label}-{}-{sequence}", std::process::id()));
        match fs::create_dir(&candidate) {
            Ok(()) => {
                layout::sync(&candidate)?;
                return Ok(candidate);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("I/O: {error}")),
        }
    }
    Err("could not create a fresh private directory".into())
}
