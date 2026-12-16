//! Sparse frame isolation: one damaged piece, a short file and a foreign file.
//!
//! Damage is applied while no service holds the tier, so a verification pass
//! never sees a file change underneath it. Reads then run on a clean bind that
//! has no scrub, and repair runs on its own bind afterwards.
use super::support::*;
use std::collections::BTreeMap;

const POSITIONS: usize = 24;
const WIDTH: usize = 2;

/// A sealed, healthy extent prefix, its independent answers and its real files.
fn sealed() -> (
    tempfile::TempDir,
    Answers,
    BTreeMap<(usize, String), Vec<u8>>,
) {
    let dir = sample(POSITIONS);
    let root = dir.path();
    let answers = reference(root);
    assert_eq!(seal_backlog(root, POSITIONS), (POSITIONS / ROWS) as u64);
    let mut server = bind(root, Plan::extents(WIDTH)).unwrap();
    let mut c = server.client();
    ready(&mut c, POSITIONS as u64);
    let state = wait_ranges(&mut c, (POSITIONS / ROWS) as u64);
    assert_eq!(state.extents, (POSITIONS / ROWS / WIDTH) as u64);
    let files = read_extents(root);
    assert_eq!(state.files, files.len() as u64);
    assert_eq!(state.coded_bytes, total(&files));
    server.stop();
    (dir, answers, files)
}

/// Bind read-only over the damaged prefix, prove exact answers, then close.
fn assert_serves(root: &Path, answers: &Answers) {
    let mut server = bind(root, Plan::extents(WIDTH)).unwrap();
    let mut c = server.client();
    let code = c.tier_code().unwrap();
    assert_eq!(code.available_mask, u8::MAX, "a damaged file is not a loss");
    let cut = c.pin("main", None).unwrap();
    assert_answers(&mut c, &cut, answers);
    server.stop();
}

#[test]
fn one_changed_byte_isolates_one_range_and_rebuilds_one_physical_file() {
    let (dir, answers, original) = sealed();
    let root = dir.path();

    // The first byte of a real extent file is the first range's first shard
    // byte: there is no file header to absorb it.
    let (slot, name) = original.keys().next().cloned().unwrap();
    let path = member(root, slot).join(format!("{name}.qex"));
    let mut bytes = fs::read(&path).unwrap();
    bytes[0] ^= 0xff;
    fs::write(&path, &bytes).unwrap();

    // The affected range is reconstructed from another pair; every other range
    // in the same file is untouched.
    assert_serves(root, &answers);

    let mut server = bind(root, Plan::extents(WIDTH).serial_scrub(5)).unwrap();
    let mut c = server.client();
    ready(&mut c, POSITIONS as u64);
    let healed = wait_scrub(&mut c, "a repaired sweep", |state| {
        state.work.members[slot].repaired > 0
    });
    assert_eq!(
        healed.work.members[slot].damaged, 1,
        "one changed byte widened into a whole extent of logical pieces"
    );
    assert_eq!(
        healed.work.members[slot].created, 0,
        "a present file was recreated instead of repaired"
    );
    assert_eq!(
        healed.work.members[slot].written_bytes,
        bytes.len() as u64,
        "a repair rewrites the whole physical file"
    );
    let repaired = read_extents(root);
    assert_eq!(
        repaired.get(&(slot, name.clone())),
        original.get(&(slot, name.clone())),
        "the repaired extent is not the original concatenation"
    );
    assert_eq!(repaired, original, "another extent changed");
    let cut = c.pin("main", None).unwrap();
    assert_answers(&mut c, &cut, &answers);
    let state = c.code_extents().unwrap();
    assert_eq!(
        (state.files, state.coded_bytes),
        (original.len() as u64, total(&original)),
        "a repair changed the extent inventory"
    );
    server.stop();
}

#[test]
fn a_short_or_foreign_extent_file_is_never_served_from_a_wrong_offset() {
    let (dir, answers, original) = sealed();
    let root = dir.path();

    // The last range's slice in this slot is one byte short: no read may take
    // bytes starting at the recorded offset and pretend they are complete.
    let (slot, name) = original.keys().next().cloned().unwrap();
    let path = member(root, slot).join(format!("{name}.qex"));
    let bytes = fs::read(&path).unwrap();
    fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
    // A file the catalog never referenced is not a range and is never read.
    let stray = member(root, slot).join(format!("{}.qex", "ab".repeat(32)));
    fs::write(&stray, b"not a coded shard").unwrap();
    assert_serves(root, &answers);

    let mut server = bind(root, Plan::extents(WIDTH).serial_scrub(5)).unwrap();
    let mut c = server.client();
    ready(&mut c, POSITIONS as u64);
    let healed = wait_scrub(&mut c, "a repaired sweep", |state| {
        state.work.members[slot].repaired > 0
    });
    assert_eq!(
        healed.work.members[slot].created, 0,
        "a short file was recreated instead of repaired"
    );
    assert_eq!(
        fs::read(&path).unwrap(),
        bytes,
        "the short extent was not restored exactly"
    );
    let state = c.code_extents().unwrap();
    assert_eq!(
        (state.files, state.coded_bytes),
        (original.len() as u64, total(&original)),
        "a directory entry decided what a range contains"
    );
    let cut = c.pin("main", None).unwrap();
    assert_answers(&mut c, &cut, &answers);
    server.stop();
}
