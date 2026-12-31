//! One separate process overwriting and syncing a shared sidecar on slot boundaries.
mod plan;
mod process;
mod worker;

use process::{Active, Event};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub(super) struct Competitor {
    slots: usize,
    busy: bool,
    origin: Option<Instant>,
    active: Option<Active>,
}

impl Competitor {
    pub(super) fn prepare(dir: &Path, busy: bool, slots: usize) -> io::Result<Self> {
        let slots = plan::validate_slots(slots)?;
        let parent = validate_parent_dir(dir)?;
        let root = parent.join(plan::WORKLOAD_DIR);
        fs::DirBuilder::new().mode(0o700).create(&root)?;
        let marker = root.join(plan::ROOT_MARKER);
        let mut marker_file = create_private(&marker)?;
        marker_file.write_all(plan::ROOT_MARKER_TEXT)?;
        marker_file.sync_all()?;
        drop(marker_file);
        let sidecar = root.join(plan::SIDECAR_FILE);
        let mut file = create_private(&sidecar)?;
        let mut buffer = vec![0u8; plan::OP_BYTES];
        for block in 0..plan::BLOCKS {
            buffer.fill(!plan::fill_byte(block));
            file.write_all(&buffer)?;
        }
        file.sync_data()?;
        drop(file);
        File::open(&root)?.sync_all()?;
        worker::validate_root(&root)?;
        drop(worker::open_sidecar(&root)?);
        let active = if busy {
            Some(process::spawn_worker(&root, slots)?)
        } else {
            None
        };
        Ok(Self {
            slots,
            busy,
            origin: None,
            active,
        })
    }

    pub(super) fn start(&mut self, origin: Instant) -> io::Result<()> {
        if self.origin.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "crosswind load already started",
            ));
        }
        if !self.busy {
            self.origin = Some(origin);
            return Ok(());
        }
        let elapsed = origin.elapsed().as_nanos();
        let active = self
            .active
            .as_mut()
            .ok_or_else(|| io::Error::other("crosswind load worker missing"))?;
        let stdin = active
            .stdin
            .as_mut()
            .ok_or_else(|| io::Error::other("crosswind load start pipe missing"))?;
        self.origin = Some(origin);
        if let Err(error) = writeln!(stdin, "{elapsed}") {
            if let Some(mut active) = self.active.take() {
                active.shutdown();
            }
            self.origin = None;
            return Err(error);
        }
        Ok(())
    }

    pub(super) fn finish(mut self) -> io::Result<Vec<(u64, u64)>> {
        let origin = self
            .origin
            .take()
            .ok_or_else(|| io::Error::other("load never started"))?;
        if !self.busy {
            return Ok(Vec::new());
        }
        let mut active = self
            .active
            .take()
            .ok_or_else(|| io::Error::other("crosswind load worker missing"))?;
        let count = u32::try_from(self.slots).map_err(|_| io::Error::other("slot overflow"))?;
        let window = plan::SLOT_DURATION
            .checked_mul(count)
            .ok_or_else(|| io::Error::other("slot window overflow"))?;
        let deadline = origin
            .checked_add(window)
            .and_then(|value| value.checked_add(plan::FINISH_GRACE))
            .ok_or_else(|| io::Error::other("deadline overflow"))?;
        let wait = deadline.saturating_duration_since(Instant::now());
        let raw = match active.events.recv_timeout(wait) {
            Ok(Event::Done(result)) => result?,
            Ok(Event::Ready) => return Err(io::Error::other("repeated load ready")),
            Err(e) => return Err(io::Error::other(format!("missing load completion: {e}"))),
        };
        active.join_reader();
        let (status, killed) = active.reap_until(deadline)?;
        if killed || !status.is_some_and(|s| s.success()) {
            return Err(io::Error::other("load failed or exceeded its deadline"));
        }
        let receipts: Vec<(u64, u64)> = raw
            .into_iter()
            .map(|(slot, at)| {
                let micros = u64::try_from(at.saturating_duration_since(origin).as_micros())
                    .unwrap_or(u64::MAX);
                (slot, micros)
            })
            .collect();
        Ok(receipts)
    }
}

fn validate_parent_dir(dir: &Path) -> io::Result<PathBuf> {
    let meta = fs::symlink_metadata(dir)?;
    let private = meta.file_type().is_dir()
        && !meta.file_type().is_symlink()
        && meta.uid() == rustix::process::geteuid().as_raw()
        && meta.mode() & 0o022 == 0;
    if !private {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "crosswind parent directory is not owned and private",
        ));
    }
    fs::canonicalize(dir)
}

fn nofollow() -> i32 {
    rustix::fs::OFlags::NOFOLLOW.bits() as i32
}

fn create_private(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(nofollow())
        .open(path)
}

#[cfg(test)]
use std::os::unix::fs::PermissionsExt;

#[cfg(test)]
fn private_temp() -> io::Result<tempfile::TempDir> {
    let permissions = fs::Permissions::from_mode(0o700);
    tempfile::Builder::new()
        .prefix("qoredb-crosswind-")
        .permissions(permissions)
        .tempdir()
}

#[cfg(test)]
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = create_private(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
#[test]
fn slot_admission_skips_missed_slots_without_catch_up() {
    assert_eq!(plan::step(0, 0, 4), plan::Step::Issue);
    assert_eq!(plan::step(plan::SLOT_NS - 1, 0, 4), plan::Step::Issue);
    assert_eq!(plan::step(plan::SLOT_NS, 0, 4), plan::Step::Skip(1));
    let elapsed = 3 * plan::SLOT_NS + plan::SLOT_NS / 2;
    assert_eq!(plan::step(elapsed, 0, 4), plan::Step::Skip(3));
    assert_eq!(plan::step(elapsed, 3, 4), plan::Step::Issue);
    assert_eq!(plan::step(4 * plan::SLOT_NS, 0, 4), plan::Step::Done);
    assert_eq!(plan::step(0, 0, 0), plan::Step::Done);
    assert_eq!(plan::step(1_000_000, 2, 4), plan::Step::Wait(15_000_000));
    assert!(plan::validate_slots(plan::MAX_SLOTS).is_ok());
    assert!(plan::validate_slots(plan::MAX_SLOTS + 1).is_err());
}

#[cfg(test)]
#[test]
fn slot_offsets_wrap_and_remain_bounded() {
    assert_eq!(plan::offset(0), 0);
    assert_eq!(plan::offset(1), plan::OP_BYTES as u64);
    assert_eq!(
        plan::offset(plan::BLOCKS - 1),
        (plan::BLOCKS - 1) * plan::OP_BYTES as u64
    );
    assert_eq!(plan::offset(plan::BLOCKS), 0);
    for slot in [0, 1, 255, 256, 8191] {
        let offset = plan::offset(slot);
        assert!(offset + plan::OP_BYTES as u64 <= plan::SIDECAR_BYTES);
        assert_eq!(offset % plan::OP_BYTES as u64, 0);
    }
    assert_eq!(plan::fill_byte(0), 0);
    assert_eq!(plan::fill_byte(251), 0);
    assert_eq!(plan::fill_byte(252), 1);
}

#[cfg(test)]
#[test]
fn receipts_must_be_in_range_and_strictly_ordered() -> io::Result<()> {
    assert_eq!(plan::parse_receipt("0", 4, None)?, 0);
    assert_eq!(plan::parse_receipt("3", 4, Some(0))?, 3);
    for (rest, slots, last) in [
        ("4", 4, None),
        ("2", 4, Some(2)),
        ("1", 4, Some(2)),
        ("1 2", 4, None),
        ("-1", 4, None),
        ("+1", 4, None),
        ("", 4, None),
        ("x", 4, None),
        ("0", 0, None),
    ] {
        assert!(plan::parse_receipt(rest, slots, last).is_err());
    }
    assert_eq!(plan::parse_receipt("8191", 8192, Some(8190))?, 8191);
    Ok(())
}

#[cfg(test)]
#[test]
fn parent_directory_is_owned_and_not_group_or_world_writable() -> io::Result<()> {
    let temp = private_temp()?;
    assert!(validate_parent_dir(temp.path()).is_ok());
    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o755))?;
    assert!(validate_parent_dir(temp.path()).is_ok());
    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o777))?;
    assert!(validate_parent_dir(temp.path()).is_err());
    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700))?;
    Ok(())
}

#[cfg(test)]
#[test]
fn root_marker_and_bounded_sidecar_are_validated() -> io::Result<()> {
    let temp = private_temp()?;
    let root = temp.path().join(plan::WORKLOAD_DIR);
    fs::DirBuilder::new().mode(0o700).create(&root)?;
    assert!(worker::validate_root(&root).is_err());
    write_private(&root.join(plan::ROOT_MARKER), plan::ROOT_MARKER_TEXT)?;
    worker::validate_root(&root)?;
    let sidecar_path = root.join(plan::SIDECAR_FILE);
    let file = create_private(&sidecar_path)?;
    file.set_len(plan::SIDECAR_BYTES)?;
    drop(file);
    assert_eq!(
        worker::open_sidecar(&root)?.metadata()?.len(),
        plan::SIDECAR_BYTES
    );
    let file = OpenOptions::new().write(true).open(&sidecar_path)?;
    file.set_len(1)?;
    drop(file);
    assert!(worker::open_sidecar(&root).is_err());
    fs::remove_file(&sidecar_path)?;
    std::os::unix::fs::symlink(temp.path().join("target"), &sidecar_path)?;
    assert!(worker::open_sidecar(&root).is_err());
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "child process entry for crosswind load writer"]
fn child_worker() -> io::Result<()> {
    worker::child_entry()
}
