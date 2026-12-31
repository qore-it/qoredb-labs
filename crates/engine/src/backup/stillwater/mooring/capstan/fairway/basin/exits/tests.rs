use super::*;
use crate::Result;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

const STRUCTURAL_SHA256: &str = "fa243be1de29905395eb23e133650bfb2c581b6d6abf4eb9fa55500e02fb9540";

fn private_tempdir() -> Result<tempfile::TempDir> {
    let permissions = fs::Permissions::from_mode(0o700);
    Ok(tempfile::Builder::new()
        .prefix("qoredb-basin-exit-")
        .permissions(permissions)
        .tempdir()?)
}

#[test]
fn process_exits_recover_windows_and_retry_exact_replies() -> Result<()> {
    let temp = private_tempdir()?;
    let root = temp.path();
    let meta = fs::symlink_metadata(root)?;
    assert!(
        meta.file_type().is_dir()
            && meta.mode() & 0o077 == 0
            && meta.uid() == rustix::process::geteuid().as_raw()
    );
    let structural = run::exercise(root)?;
    assert_eq!(digest(structural.as_bytes()), STRUCTURAL_SHA256);
    println!("\nQOREDB_BASIN_EXIT {structural}");
    Ok(())
}

#[test]
#[ignore = "child process entry for deterministic basin publisher exits"]
fn child_publisher() -> Result<()> {
    child::publish()
}
