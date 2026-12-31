use super::*;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::Path;

mod child;
mod controls;
mod retry;
mod run;
mod setup;
#[cfg(test)]
mod tests;

pub(super) const CHILD_EXIT: i32 = 73;
pub(super) const IPC_PREFIX: &str = "BASIN_REPLY ";
pub(super) const LAST: u64 = 24;

#[derive(Default)]
pub(super) struct Tally {
    pub positions: u64,
    pub old_replies: u64,
    pub retried: u64,
    pub new_replies: u64,
    pub double_retries: u64,
    pub selected_outcomes: u64,
    pub missing_outcomes: u64,
    pub acks: u64,
    pub ack_retries: u64,
    pub pending_replayed: u64,
    pub pending_recreated: u64,
    pub tokens_preserved: u64,
    pub appended_polls: u64,
    pub carried: u64,
    pub replayed: u64,
    pub max_unmerged: u64,
    pub primaries_removed: u64,
    pub restores: u64,
    pub old_cases: u64,
    pub new_cases: u64,
    pub half_groups: u64,
    pub child_exit_code: i32,
}
const ROOT_MARKER: &str = ".basin-exit-root";
const ROOT_TEXT: &[u8] = b"basin-exit-root\n";

pub(super) fn create_private_root(root: &Path) -> Result<()> {
    std::fs::DirBuilder::new().mode(0o700).create(root)?;
    std::fs::write(root.join(ROOT_MARKER), ROOT_TEXT)?;
    check_private_root(root)
}

pub(super) fn check_private_root(root: &Path) -> Result<()> {
    let meta = std::fs::symlink_metadata(root)?;
    ensure(
        meta.file_type().is_dir()
            && !meta.file_type().is_symlink()
            && meta.mode() & 0o077 == 0
            && meta.uid() == rustix::process::geteuid().as_raw(),
        BAD,
    )?;
    let marker = std::fs::symlink_metadata(root.join(ROOT_MARKER))?;
    ensure(
        marker.file_type().is_file()
            && marker.nlink() == 1
            && std::fs::read(root.join(ROOT_MARKER))? == ROOT_TEXT,
        BAD,
    )
}
