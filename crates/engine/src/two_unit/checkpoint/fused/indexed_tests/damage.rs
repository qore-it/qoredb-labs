use std::fs;

use super::super::FusedStore;
use super::support::{self, Probe};

/// Damage a copy of the closed root, then require a refusal rather than zeros.
/// `true` means the candidate refused at open or at a read.
fn damaged_candidate(
    work: &std::path::Path,
    source: &std::path::Path,
    baseline: &support::Capture,
    label: &str,
    damage: impl FnOnce(&std::path::Path),
) -> bool {
    let copy = work.join(label);
    support::copy_root(source, &copy).expect("copy the closed root");
    damage(&copy);
    match FusedStore::open(&copy, support::options()) {
        Err(error) => {
            support::assert_closed(&error, label);
            true
        }
        Ok(store) => match support::probe_against(&store, baseline) {
            Probe::Exact => false,
            Probe::Refused(error) => {
                support::assert_closed(&error, label);
                true
            }
            Probe::Hole(detail) => {
                panic!("{label}: damaged metadata produced a hole: {detail}")
            }
        },
    }
}

/// Generations before the newest may still hold blocks the newest references,
/// so deleting one must refuse (or be provably unused) but never zero-fill.
pub(super) fn removing_a_required_old_generation_refuses() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("indexed");
    let store = support::seed_shared(&root, 128);
    let baseline = support::capture(&store);
    let newest = store.state.newest.generation;
    drop(store);
    assert!(newest >= 4, "the shared fixture keeps several generations");

    let mut checked = 0;
    let mut refused = 0;
    let mut refused_at = Vec::new();
    for generation in (newest.saturating_sub(3)..newest).rev() {
        if !support::checkpoint_path(&root, generation).is_file() {
            continue;
        }
        checked += 1;
        let label = format!("removed-{generation}");
        let damaged = damaged_candidate(tmp.path(), &root, &baseline, &label, |copy| {
            support::remove_checkpoint(copy, generation).expect("remove an older generation pack");
        });
        if damaged {
            refused += 1;
            refused_at.push(generation);
        }
    }
    assert!(checked >= 2, "several older packs must be retained");
    assert!(
        refused > 0,
        "the selected image shares blocks with a retained older pack; removing it must refuse"
    );
    println!(
        "indexed damage evidence: control=removed_old_generation checked={checked} refused={refused} refused_at={refused_at:?} newest_generation={newest} zero_fill=false"
    );
}

/// Fill a byte, reopen the untouched root, then restore it. `true` means the
/// candidate refused at open or at a read.
fn corrupt_one(
    root: &std::path::Path,
    generation: u64,
    offset: u64,
    baseline: &support::Capture,
    label: &str,
) -> bool {
    let path = support::checkpoint_path(root, generation);
    support::flip_byte(&path, offset).expect("flip an old page byte");
    let outcome = match FusedStore::open(root, support::options()) {
        Err(error) => {
            support::assert_closed(&error, label);
            true
        }
        Ok(store) => {
            let refused = match support::probe_against(&store, baseline) {
                Probe::Exact => false,
                Probe::Refused(error) => {
                    support::assert_closed(&error, label);
                    true
                }
                Probe::Hole(detail) => {
                    panic!("{label}: corrupted metadata produced a hole: {detail}")
                }
            };
            drop(store);
            refused
        }
    };
    support::flip_byte(&path, offset).expect("restore the flipped byte");
    outcome
}

/// A damaged referenced page must fail its expected-bytes check at open or read.
/// Every body block of the two pack generations the newest reuses is probed.
pub(super) fn corrupting_a_required_old_page_refuses() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("indexed");
    let store = support::seed_shared(&root, 128);
    let baseline = support::capture(&store);
    let newest = store.state.newest.generation;
    drop(store);

    let mut checked = 0;
    let mut refused = 0;
    for generation in (newest.saturating_sub(2)..newest).rev() {
        let path = support::checkpoint_path(&root, generation);
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let blocks = meta.len() / support::PAGE;
        for block in 1..blocks {
            checked += 1;
            let label = format!("corrupt-{generation}-{block}");
            refused += usize::from(corrupt_one(
                &root,
                generation,
                block * support::PAGE + 17,
                &baseline,
                &label,
            ));
        }
    }
    assert!(checked >= 2, "older packs must expose body blocks");
    assert!(
        refused > 0,
        "a referenced block with changed bytes must be refused, not zero-filled"
    );
    println!(
        "indexed damage evidence: control=corrupted_old_page checked={checked} refused={refused} newest_generation={newest} zero_fill=false"
    );
}

/// The selected newest generation is signed; damaging its header must fall back
/// to the older generation (or refuse) and must never serve a partial image.
pub(super) fn damaged_selected_header_never_serves_a_hole() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("indexed");
    let store = support::seed_rotated(&root);
    let baseline = support::capture(&store);
    let newest = store.state.newest.generation;
    assert_eq!(newest, 3);
    drop(store);

    support::flip_byte(&support::checkpoint_path(&root, newest), 0)
        .expect("damage the selected signed header");
    match FusedStore::open(&root, support::options()) {
        Err(error) => support::assert_closed(&error, "damaged selected header"),
        Ok(store) => {
            let work = store.recovery_work();
            assert_eq!(
                work.checkpoint_generation,
                newest - 1,
                "a damaged signed header must fall back to the older generation"
            );
            assert_eq!(
                work.replayed_records, 2,
                "the older anchor replays the pair"
            );
            assert_eq!(store.info().expect("fallback info").head, 8);
            assert_eq!(
                support::capture(&store),
                baseline,
                "the fallback must reproduce the acknowledged prefix exactly"
            );
            println!(
                "indexed damage evidence: control=damaged_selected_header selected_generation={} replayed={} head=8 prefix_matches=true",
                work.checkpoint_generation, work.replayed_records
            );
        }
    }
}

/// A store created without the indexed option keeps the legacy full-image
/// checkpoint and never reports indexed work.
pub(super) fn flat_stores_keep_the_legacy_image() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("flat");
    let mut store = FusedStore::create(&root, support::options()).expect("create flat fused store");
    for index in 0..support::SEED {
        store
            .commit(&support::cold_request(index))
            .expect("flat seed");
    }
    store.checkpoint().expect("first flat replacement");
    assert!(
        store.checkpoint_work().is_none(),
        "a flat store must not report indexed work"
    );
    let pinned = support::capture_cut(&store, support::SEED);
    let first = store.recovery_work();
    assert_eq!(first.checkpoint_generation, 1);
    assert_eq!(
        fs::metadata(support::checkpoint_path(&root, 1))
            .expect("flat checkpoint")
            .len(),
        first.checkpoint_file_bytes,
        "the legacy checkpoint is one full image"
    );
    assert!(
        support::checkpoint_path(&root, 1).is_file(),
        "the legacy checkpoint keeps its flat name"
    );
    drop(store);

    let mut store = FusedStore::open(&root, support::options()).expect("reopen flat store");
    assert!(
        store.checkpoint_work().is_none(),
        "opening a flat store must not switch it to indexed work"
    );
    assert_eq!(store.recovery_work().checkpoint_generation, 1);
    assert_eq!(
        support::capture_cut(&store, support::SEED),
        pinned,
        "the flat image must reproduce the seeded cut"
    );
    store
        .commit(&support::cold_request(50))
        .expect("flat tail decision");
    store.checkpoint().expect("second flat replacement");
    assert!(store.checkpoint_work().is_none());
    assert_eq!(
        fs::metadata(support::checkpoint_path(&root, 2))
            .expect("second flat checkpoint")
            .len(),
        store.recovery_work().checkpoint_file_bytes,
        "the second legacy checkpoint is still one full image"
    );
    println!(
        "indexed compatibility evidence: control=flat_legacy generations=2 full_image=true indexed_work=none head={}",
        store.info().expect("flat info").head
    );
}
