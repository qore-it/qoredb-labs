use super::{child::child_restore, exercise};
use crate::Result;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

fn private_tempdir() -> Result<tempfile::TempDir> {
    let permissions = fs::Permissions::from_mode(0o700);
    Ok(tempfile::Builder::new()
        .prefix("qoredb-jetty-")
        .permissions(permissions)
        .tempdir()?)
}

#[test]
fn interrupted_transfer_recovers_bounded_suffix_and_refuses_orphan() -> Result<()> {
    let temp = private_tempdir()?;
    let root = temp.path();
    let metadata = fs::symlink_metadata(root)?;
    assert!(metadata.file_type().is_dir() && metadata.mode() & 0o077 == 0);
    let outcome = exercise(root)?;
    println!("\nQOREDB_JETTY {}", outcome.structural);
    println!("QOREDB_JETTY_DETAIL {}", outcome.detail);
    Ok(())
}

#[test]
#[ignore = "child process entry for the deterministic interrupted restore"]
fn child_interrupted_restore() -> Result<()> {
    child_restore()
}
