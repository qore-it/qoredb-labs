//! Service-level checks for the automatic coded scrub and its safe return.
//!
//! These own only the service boundary: a healthy binding repeats fixed-prefix
//! sweeps while the store serves and grows, damaged shards are rebuilt in place,
//! a degraded binding checks the three reachable groups and parks in `waiting`
//! until an explicit, bounded handback, and no verification credit survives a
//! restart or a rebind.
use crate::support::*;
use qoredb::TierReadMode;
use qoredb::service::{CodeScrubStatus, ScrubPhase, TierOptions};

#[path = "scrub/api.rs"]
mod api;
#[path = "scrub/degraded.rs"]
mod degraded;
#[path = "scrub/healthy.rs"]
mod healthy;

/// Recorded positions in one sealed coded range.
pub(super) const ROWS: usize = 4;
/// Sealed positions every sample starts from.
pub(super) const SEALED: usize = 32;
pub(super) const INTERVAL: u64 = 20;

pub(super) fn member(root: &Path, slot: usize) -> PathBuf {
    root.join(format!("code/slot-{slot}"))
}

pub(super) fn offline(root: &Path, slot: usize) -> PathBuf {
    root.join(format!("offline-{slot}"))
}

pub(super) fn group_slots(group: u8) -> [usize; 2] {
    let first = 2 * group as usize;
    [first, first + 1]
}

/// A seeded, indexed store with its eight real coded slot directories.
pub(super) fn sample(positions: usize) -> tempfile::TempDir {
    let temp = temp();
    seed(&temp.path().join("db"), positions);
    for slot in 0..8 {
        fs::create_dir_all(member(temp.path(), slot)).unwrap();
    }
    Store::open(temp.path().join("db"), StoreOptions::default())
        .unwrap()
        .index_text(None)
        .unwrap();
    temp
}

/// A coded server that has not started, so a refused binding leaves no socket.
pub(super) fn build(
    root: &Path,
    paused: bool,
    mode: TierReadMode,
    scrub: Option<u64>,
) -> io::Result<Server> {
    let store = Store::open_without_full_repair_code(
        root.join("db"),
        StoreOptions::default(),
        &root.join("code"),
    )
    .and_then(|store| store.with_tier_reads(mode))
    .map_err(|error| io::Error::other(error.to_string()))?;
    let server = Server::bind_with_tier(
        store,
        root.join("db.sock"),
        ServerOptions::default(),
        8,
        MaintenanceOptions::default(),
        Some(PartitionOptions {
            rows: ROWS,
            hot_rows: 0,
            interval_ms: 1,
        }),
        TierOptions {
            interval_ms: 1,
            paused,
        },
    )?;
    match scrub {
        Some(interval_ms) => server.with_code_scrub(interval_ms),
        None => Ok(server),
    }
}

pub(super) fn try_serve(
    root: &Path,
    paused: bool,
    mode: TierReadMode,
    scrub: Option<u64>,
) -> io::Result<Running> {
    let socket = root.join("db.sock");
    let server = build(root, paused, mode, scrub)?;
    Ok(Running::spawn(server, &socket))
}

pub(super) fn serve(root: &Path, paused: bool, mode: TierReadMode, scrub: Option<u64>) -> Running {
    try_serve(root, paused, mode, scrub).unwrap()
}

pub(super) fn wait_sealed(c: &mut Client, through: u64) {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = c.tier_code().unwrap();
        if state.external_through == through {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "coded sealing stalled at {} with head {}",
            state.external_through,
            state.head
        );
        thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn phase_name(phase: &ScrubPhase) -> &'static str {
    match phase {
        ScrubPhase::Disabled => "disabled",
        ScrubPhase::Idle => "idle",
        ScrubPhase::Scanning => "scanning",
        ScrubPhase::Waiting => "waiting",
        ScrubPhase::Returning => "returning",
        ScrubPhase::Complete => "complete",
    }
}

pub(super) fn same_phase(phase: &ScrubPhase, other: &ScrubPhase) -> bool {
    std::mem::discriminant(phase) == std::mem::discriminant(other)
}

pub(super) fn wait_scrub(
    c: &mut Client,
    what: &str,
    mut done: impl FnMut(&CodeScrubStatus) -> bool,
) -> CodeScrubStatus {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = c.code_scrub().unwrap();
        if done(&state) {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "scrub did not reach {what}: phase {} head {} sealed {} target {}/{} through {}/{} passes {} verified {}/{}",
            phase_name(&state.phase),
            state.head,
            state.external_through,
            state.target_through,
            state.target_ranges,
            state.through,
            state.ranges,
            state.passes,
            state.verified_through,
            state.verified_ranges
        );
        thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn wait_phase(c: &mut Client, phase: ScrubPhase) -> CodeScrubStatus {
    let wanted = phase_name(&phase);
    wait_scrub(c, wanted, |state| same_phase(&state.phase, &phase))
}

/// The cursor, its fixed target and the credited prefix agree on range boundaries.
pub(super) fn assert_cursor(state: &CodeScrubStatus, sealed: u64) {
    let rows = ROWS as u64;
    assert_eq!(state.external_through, sealed, "the sealed prefix moved");
    assert_eq!(
        state.target_through % rows,
        0,
        "the target is inside a range"
    );
    assert_eq!(state.target_ranges, state.target_through / rows);
    assert_eq!(state.through % rows, 0, "the cursor is inside a range");
    assert_eq!(state.ranges, state.through / rows);
    assert!(
        state.through <= state.target_through,
        "the cursor passed its fixed target"
    );
    assert!(
        state.target_through <= sealed,
        "the target passed the sealed prefix"
    );
    assert!(
        state.verified_through <= state.target_through,
        "credit exceeds the fixed target"
    );
    assert_eq!(state.verified_ranges, state.verified_through / rows);
}

pub(super) fn written(state: &CodeScrubStatus) -> u64 {
    state
        .work
        .members
        .iter()
        .map(|member| member.written_bytes)
        .sum()
}

pub(super) fn assert_clean_sweep(
    root: &Path,
    state: &CodeScrubStatus,
    sealed: u64,
    interval_ms: u64,
) {
    assert_eq!(state.interval_ms, Some(interval_ms));
    assert_eq!(state.held_group, None, "a healthy binding holds no group");
    assert!(
        same_phase(&state.phase, &ScrubPhase::Idle)
            || same_phase(&state.phase, &ScrubPhase::Scanning),
        "a healthy binding is {}",
        phase_name(&state.phase)
    );
    assert_cursor(state, sealed);
    assert!(state.passes >= 1, "no sweep has completed");
    assert!(state.work.pair_checks > 0, "no pair was checked");
    assert_eq!(
        state.work.pair_rejections, 0,
        "an intact prefix rejected a pair"
    );
    assert!(state.work.shard_bytes > 0);
    assert!(state.work.record_bytes > 0);
    assert!(state.work.route_bytes > 0);
    assert!(state.work.work_us > 0);
    assert!(state.work.max_work_us <= state.work.work_us);
    assert_eq!(state.work.members.len(), 8);
    for group in 0..4 {
        assert_eq!(group_files(root, group).len() as u64, sealed / ROWS as u64);
        let checks: u64 = group_slots(group)
            .iter()
            .map(|&slot| state.work.members[slot].checked)
            .sum();
        assert_eq!(
            checks, state.work.scanned_ranges,
            "wrong number of checks in group {group}"
        );
    }
    for (slot, work) in state.work.members.iter().enumerate() {
        let n = slot_files(&member(root, slot)).len() as u64;
        assert!(
            work.checked >= n,
            "slot {slot} did not cover its {n} shards"
        );
        assert_eq!(work.checked == 0, n == 0, "wrong occupancy for slot {slot}");
        assert_eq!(
            (work.missing, work.damaged),
            (0, 0),
            "slot {slot} lost a shard"
        );
        assert_eq!(
            (work.created, work.repaired),
            (0, 0),
            "slot {slot} was rewritten"
        );
    }
}

pub(super) fn slot_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|p| !p.file_name().unwrap().to_string_lossy().starts_with('.'))
        .collect();
    files.sort();
    files
}

pub(super) fn group_files(root: &Path, group: u8) -> Vec<PathBuf> {
    group_slots(group)
        .into_iter()
        .flat_map(|slot| slot_files(&member(root, slot)))
        .collect()
}

// Digest placement can put every range in either member of a pair.
pub(super) fn shards(
    root: &Path,
    group: u8,
    dir: fn(&Path, usize) -> PathBuf,
) -> Vec<(usize, PathBuf)> {
    group_slots(group)
        .into_iter()
        .flat_map(|slot| {
            slot_files(&dir(root, slot))
                .into_iter()
                .map(move |p| (slot, p))
        })
        .collect()
}

#[test]
fn fault_targets_follow_the_populated_member_of_a_pair() {
    let scratch = temp();
    let root = scratch.path();
    for slot in group_slots(2) {
        fs::create_dir_all(member(root, slot)).unwrap();
    }
    let a = member(root, 5).join("a.qpk");
    let b = member(root, 5).join("b.qpk");
    for path in [&a, &b, &member(root, 4).join(".private")] {
        fs::write(path, b"shard").unwrap();
    }
    assert_eq!(shards(root, 2, member), [(5, a), (5, b)]);
}

pub(super) fn snapshot_group(root: &Path, group: u8) -> Vec<(PathBuf, Vec<u8>)> {
    group_files(root, group)
        .into_iter()
        .map(|path| {
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect()
}

/// Every shard of the group still holds exactly the bytes it held before.
pub(super) fn assert_group_matches(snapshot: &[(PathBuf, Vec<u8>)]) {
    assert!(!snapshot.is_empty(), "no coded shard was recorded");
    for (path, bytes) in snapshot {
        let now = fs::read(path)
            .unwrap_or_else(|error| panic!("missing coded shard {}: {error}", path.display()));
        assert_eq!(&now, bytes, "coded shard changed: {}", path.display());
    }
}

pub(super) fn move_group(root: &Path, group: u8, hide: bool) {
    for slot in group_slots(group) {
        let (from, to) = (member(root, slot), offline(root, slot));
        if hide {
            fs::rename(&from, &to).unwrap();
        } else {
            fs::rename(&to, &from).unwrap();
        }
    }
}

/// Lose every shard of a group but keep its replacement directories in place.
pub(super) fn clear_group(root: &Path, group: u8) {
    for path in group_files(root, group) {
        fs::remove_file(path).unwrap();
    }
}

/// A handback that must not be admitted, whether it errors or answers false.
pub(super) fn refused(c: &mut Client, group: u8) -> bool {
    !c.code_scrub_return(group).unwrap_or(false)
}
