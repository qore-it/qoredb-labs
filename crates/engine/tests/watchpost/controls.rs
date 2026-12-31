use super::fixture::Fixture;
use super::wire::{
    Refusal, Selection, Snapshot, check_advance, digest_json, seal_snapshot, select, validate_local,
};
use qoredb::{Conflict, TransactionStatus};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
#[derive(Clone, Copy, Debug, Default)]
pub struct Costs {
    pub bytes: u64,
    pub file_syncs: u64,
    pub dir_syncs: u64,
}
pub const STOPS: [&str; 9] = [
    "before",
    "snap_write",
    "snap_sync",
    "snap_rename",
    "snap_dir",
    "wit_write",
    "wit_sync",
    "wit_rename",
    "wit_dir",
];
fn sync_dir(path: &Path) {
    File::open(path).unwrap().sync_all().unwrap();
}
fn write_temp(path: &Path, bytes: &[u8]) -> File {
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
        .unwrap();
    file.write_all(bytes).unwrap();
    file
}
pub fn publish(
    local: &Path,
    witness: &Path,
    generation: u64,
    snapshot_bytes: &[u8],
    selection_bytes: &[u8],
    stop: Option<&str>,
    costs: &mut Costs,
) {
    let entries = [
        (
            local.join(format!("snapshot-{generation}.json")),
            local.join(format!(".snapshot-{generation}.tmp")),
            local,
            snapshot_bytes,
        ),
        (
            witness.join("selection.json"),
            witness.join(".selection.tmp"),
            witness,
            selection_bytes,
        ),
    ];
    for (phase, (final_path, tmp_path, dir, bytes)) in entries.iter().enumerate() {
        if phase == 0 && stop == Some("before") {
            return;
        }
        let file = write_temp(tmp_path, bytes);
        costs.bytes += bytes.len() as u64;
        if stop == Some(["snap_write", "wit_write"][phase]) {
            return;
        }
        file.sync_all().unwrap();
        costs.file_syncs += 1;
        if stop == Some(["snap_sync", "wit_sync"][phase]) {
            return;
        }
        drop(file);
        fs::rename(tmp_path, final_path).unwrap();
        if stop == Some(["snap_rename", "wit_rename"][phase]) {
            return;
        }
        sync_dir(dir);
        costs.dir_syncs += 1;
        if stop == Some(["snap_dir", "wit_dir"][phase]) {
            return;
        }
    }
}
fn read_bytes(path: &Path) -> Result<Vec<u8>, Refusal> {
    let file = File::open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "missing"
        } else {
            "decode"
        }
    })?;
    let mut raw = Vec::new();
    file.take(65_537)
        .read_to_end(&mut raw)
        .map_err(|_| "decode")?;
    if raw.len() > 65_536 {
        return Err("capacity");
    }
    Ok(raw)
}
pub fn load_snapshot(path: &Path) -> Result<Snapshot, Refusal> {
    serde_json::from_slice(&read_bytes(path)?).map_err(|_| "decode")
}
pub fn load_selection(path: &Path) -> Result<Selection, Refusal> {
    serde_json::from_slice(&read_bytes(path)?).map_err(|_| "decode")
}
pub fn select_files(snapshot: &Path, witness: &Path) -> Result<(), Refusal> {
    select(&load_snapshot(snapshot)?, &load_selection(witness)?)
}
pub fn snapshot_path(local: &Path, generation: u64) -> PathBuf {
    local.join(format!("snapshot-{generation}.json"))
}
pub fn witness_path(witness: &Path) -> PathBuf {
    witness.join("selection.json")
}
pub fn publish_rotation(
    local: &Path,
    witness: &Path,
    previous: Option<&Selection>,
    snapshot: &Snapshot,
    costs: &mut Costs,
) {
    let selection = snapshot.selection();
    validate_local(snapshot).unwrap();
    if let Some(prior) = previous {
        assert_eq!(load_selection(&witness_path(witness)).unwrap(), *prior);
    } else {
        assert!(!witness_path(witness).exists());
    }
    check_advance(previous, &selection).unwrap();
    publish(
        local,
        witness,
        snapshot.generation,
        &serde_json::to_vec(snapshot).unwrap(),
        &serde_json::to_vec(&selection).unwrap(),
        None,
        costs,
    );
}
fn mutated<T: Clone>(base: &T, change: impl FnOnce(&mut T)) -> T {
    let mut copy = base.clone();
    change(&mut copy);
    copy
}
fn altered(snapshot: &Snapshot, request_id: &str, ack: Option<u64>) -> Snapshot {
    let mut records = snapshot.records.clone();
    let mut state = snapshot.state.clone();
    for effect in &mut records {
        if effect.request_id == request_id
            && let Some(outcome) = &mut effect.outcome
        {
            outcome.status = TransactionStatus::Conflict;
            outcome.conflict = Some(Conflict::Condition { index: 0 });
            outcome.sequence = None;
            outcome.events = 0;
            state.retry_sha256 =
                digest_json(&(state.retry_sha256.as_str(), request_id, "conflict"));
        }
        if effect.request_id == super::fixture::CONSUMER
            && let Some(value) = ack
            && effect.acknowledged.is_some()
        {
            effect.acknowledged = Some(value);
        }
    }
    if let Some(value) = ack {
        state.consumer_acknowledged = value;
    }
    seal_snapshot(snapshot.base.clone(), state, records, snapshot.generation)
}
fn event_accept(snapshot: &Snapshot, witness: &Snapshot) -> bool {
    validate_local(snapshot).is_ok()
        && snapshot.state.info.store_id == witness.state.info.store_id
        && snapshot.state.info.head == witness.state.info.head
        && snapshot.state.info.events == witness.state.info.events
        && snapshot.state.feed_sha256 == witness.state.feed_sha256
}
#[derive(Default)]
pub struct RefusalSummary {
    pub controls: usize,
    pub local_accepts: usize,
    pub event_accepts: usize,
    pub exact_refuses: usize,
    pub fabricated_local: usize,
    pub fabricated_exact: usize,
}
pub fn refusal_controls(root: &Path, fixture: &Fixture) -> RefusalSummary {
    let scratch = root.join("controls");
    fs::create_dir_all(&scratch).unwrap();
    let (current, previous) = (&fixture.snapshots[3], &fixture.snapshots[2]);
    let (current_sel, previous_sel) = (&fixture.selections[3], &fixture.selections[2]);
    let current_path = scratch.join("current.snapshot");
    let witness_path = scratch.join("selection.json");
    let (absent_snapshot, absent_witness) = (
        scratch.join("absent.snapshot"),
        scratch.join("absent.selection"),
    );
    let (damaged_snapshot, damaged_witness) = (
        scratch.join("damaged.snapshot"),
        scratch.join("damaged.selection"),
    );
    fs::write(&current_path, serde_json::to_vec(current).unwrap()).unwrap();
    fs::write(&witness_path, serde_json::to_vec(current_sel).unwrap()).unwrap();
    fs::write(&damaged_snapshot, b"{broken").unwrap();
    fs::write(&damaged_witness, b"not-json").unwrap();
    let bad_schema = mutated(current, |s| s.schema = "bad".into());
    let bad_store = mutated(current, |s| {
        s.state.info.store_id = qoredb::StoreId([7; 16])
    });
    let bad_store_w = mutated(current_sel, |w| w.store_id = qoredb::StoreId([8; 16]));
    let bad_base = mutated(current, |s| s.tip.base_sha256 = "00".repeat(32));
    let bad_base_w = mutated(current_sel, |w| w.base_sha256 = "00".repeat(32));
    let bad_pos = mutated(current_sel, |w| w.position.head += 1);
    let bad_contents = mutated(current_sel, |w| w.contents_sha256 = "00".repeat(32));
    let bad_auth = mutated(current_sel, |w| w.high_water_generation = 2);
    let future_w = mutated(current_sel, |w| {
        w.generation = 7;
        w.high_water_generation = 7;
    });
    let mixed_old_rec = mutated(current, |s| s.records = previous.records.clone());
    let mixed_new_rec = mutated(previous, |s| s.records = current.records.clone());
    let bad_record = mutated(current, |s| {
        s.records[0].outcome.as_mut().unwrap().status = TransactionStatus::Conflict;
    });
    let equal_old = &fixture.snapshots[1];
    let equal_new = &fixture.snapshots[2];
    let equal_sel = &fixture.selections[2];
    let altered_equal = altered(equal_new, "n-nonwrite", Some(2));
    let fabricated = altered(current, "lost-reply", None);
    let checks = [
        (select_files(&current_path, &absent_witness), "missing"),
        (select_files(&absent_snapshot, &witness_path), "missing"),
        (select_files(&damaged_snapshot, &witness_path), "decode"),
        (select_files(&current_path, &damaged_witness), "decode"),
        (select(&bad_schema, current_sel), "schema"),
        (validate_local(&bad_store), "store"),
        (select(current, &bad_store_w), "store"),
        (validate_local(&bad_base), "base"),
        (select(current, &bad_base_w), "base"),
        (select(current, &bad_pos), "position"),
        (select(current, &bad_contents), "contents"),
        (select(previous, current_sel), "stale"),
        (select(current, previous_sel), "future"),
        (select(current, &bad_auth), "authority"),
        (select(current, &future_w), "stale"),
        (validate_local(&mixed_old_rec), "records"),
        (validate_local(&mixed_new_rec), "records"),
        (validate_local(&bad_record), "records"),
        (
            check_advance(Some(current_sel), previous_sel),
            "not-advancing",
        ),
        (select(equal_old, equal_sel), "stale"),
        (select(&altered_equal, equal_sel), "contents"),
        (select(&fabricated, current_sel), "contents"),
    ];
    for (i, (result, want)) in checks.iter().enumerate() {
        assert_eq!(*result, Err(*want), "control {i}");
    }
    check_advance(Some(previous_sel), current_sel).unwrap();
    assert!(!event_accept(&fixture.snapshots[2], &fixture.snapshots[3]));
    let mut summary = RefusalSummary {
        controls: checks.len(),
        ..Default::default()
    };
    summary.local_accepts = usize::from(validate_local(equal_old).is_ok())
        + usize::from(validate_local(equal_new).is_ok())
        + usize::from(validate_local(&altered_equal).is_ok());
    summary.event_accepts = usize::from(event_accept(equal_old, equal_new))
        + usize::from(event_accept(equal_new, equal_new))
        + usize::from(event_accept(&altered_equal, equal_new));
    summary.exact_refuses = 3;
    summary.fabricated_local = usize::from(validate_local(&fabricated).is_ok());
    summary.fabricated_exact = 1;
    summary
}
#[derive(Default)]
pub struct MatrixSummary {
    pub cases: usize,
    pub allowed_current: usize,
    pub allowed_rollback_limit: usize,
    pub refused: usize,
}
pub fn matrix(fixture: &Fixture) -> MatrixSummary {
    let (old, current) = (&fixture.snapshots[1], &fixture.snapshots[2]);
    let (old_sel, current_sel) = (&fixture.selections[1], &fixture.selections[2]);
    assert_eq!(old.base, current.base);
    let mut summary = MatrixSummary::default();
    for records_src in 0..3 {
        for tip_src in 0..2 {
            for state_src in 0..2 {
                for witness_src in 0..3 {
                    let records = match records_src {
                        0 => old.records.clone(),
                        1 => current.records.clone(),
                        _ => [old.records.as_slice(), current.records.as_slice()].concat(),
                    };
                    let snapshot = Snapshot {
                        schema: current.schema.clone(),
                        base: current.base.clone(),
                        generation: if tip_src == 0 {
                            old.generation
                        } else {
                            current.generation
                        },
                        records,
                        state: if state_src == 0 {
                            old.state.clone()
                        } else {
                            current.state.clone()
                        },
                        tip: if tip_src == 0 {
                            old.tip.clone()
                        } else {
                            current.tip.clone()
                        },
                    };
                    let result = match witness_src {
                        0 => select(&snapshot, old_sel),
                        1 => select(&snapshot, current_sel),
                        _ => Err("missing"),
                    };
                    let all_old = records_src == 0 && tip_src == 0 && state_src == 0;
                    let all_current = records_src == 1 && tip_src == 1 && state_src == 1;
                    let expected = match (witness_src, all_current, all_old) {
                        (1, true, _) => 1,
                        (0, _, true) => 2,
                        _ => 0,
                    };
                    let actual = if result.is_ok() {
                        match (witness_src, all_current, all_old) {
                            (1, true, _) => 1,
                            (0, _, true) => 2,
                            _ => panic!("unexpected matrix acceptance"),
                        }
                    } else {
                        0
                    };
                    assert_eq!(
                        actual, expected,
                        "matrix {records_src}/{tip_src}/{state_src}/{witness_src}"
                    );
                    summary.cases += 1;
                    match actual {
                        1 => summary.allowed_current += 1,
                        2 => summary.allowed_rollback_limit += 1,
                        _ => summary.refused += 1,
                    }
                }
            }
        }
    }
    summary
}
pub fn interruption_cases(root: &Path, old: &Snapshot, new: &Snapshot, costs: &mut Costs) -> usize {
    let mut cases = 0usize;
    let new_bytes = serde_json::to_vec(new).unwrap();
    let new_sel = new.selection();
    let new_sel_bytes = serde_json::to_vec(&new_sel).unwrap();
    for stop in STOPS {
        let dir = root.join(format!("interrupt-{stop}"));
        let local = dir.join("local");
        let witness = dir.join("witness");
        fs::create_dir_all(&local).unwrap();
        fs::create_dir_all(&witness).unwrap();
        publish_rotation(&local, &witness, None, old, costs);
        publish(
            &local,
            &witness,
            new.generation,
            &new_bytes,
            &new_sel_bytes,
            Some(stop),
            costs,
        );
        let (new_path, old_path) = (
            snapshot_path(&local, new.generation),
            snapshot_path(&local, old.generation),
        );
        let wit = witness_path(&witness);
        let witness_is_new = matches!(stop, "wit_rename" | "wit_dir");
        assert_eq!(
            load_selection(&wit).unwrap() == new_sel,
            witness_is_new,
            "{stop}"
        );
        let new_present = matches!(
            stop,
            "snap_rename" | "snap_dir" | "wit_write" | "wit_sync" | "wit_rename" | "wit_dir"
        );
        assert_eq!(new_path.exists(), new_present, "{stop}");
        assert!(old_path.exists());
        if !new_present {
            assert_eq!(select_files(&new_path, &wit).unwrap_err(), "missing");
            assert_eq!(select_files(&old_path, &wit), Ok(()));
        } else if !witness_is_new {
            assert_eq!(select_files(&new_path, &wit).unwrap_err(), "future");
            assert_eq!(select_files(&old_path, &wit), Ok(()));
        } else {
            assert_eq!(select_files(&new_path, &wit), Ok(()));
            assert_eq!(select_files(&old_path, &wit).unwrap_err(), "stale");
        }
        cases += 1;
    }
    cases
}
pub fn simultaneous_rollback(
    root: &Path,
    old: &Snapshot,
    current: &Snapshot,
    costs: &mut Costs,
) -> bool {
    let dir = root.join("rollback-everything");
    let (local, witness) = (dir.join("local"), dir.join("witness"));
    fs::create_dir_all(&local).unwrap();
    fs::create_dir_all(&witness).unwrap();
    publish_rotation(&local, &witness, None, old, costs);
    let old_path = snapshot_path(&local, old.generation);
    let external = witness_path(&witness);
    let prior_bytes = fs::read(&external).unwrap();
    publish_rotation(&local, &witness, Some(&old.selection()), current, costs);
    let latest = snapshot_path(&local, current.generation);
    assert_eq!(select_files(&latest, &external), Ok(()));
    fs::remove_file(latest).unwrap();
    sync_dir(&local);
    costs.dir_syncs += 1;
    assert_eq!(select_files(&old_path, &external), Err("stale"));
    // Fault injection, not a permitted advancement by the trusted writer.
    let file = write_temp(&external, &prior_bytes);
    costs.bytes += prior_bytes.len() as u64;
    file.sync_all().unwrap();
    costs.file_syncs += 1;
    drop(file);
    select_files(&old_path, &external).is_ok()
}
pub fn event_only_control(fixture: &Fixture) -> (usize, usize) {
    let (old, new) = (&fixture.snapshots[1], &fixture.snapshots[2]);
    let altered_equal = altered(new, "n-nonwrite", Some(2));
    let accepted = usize::from(event_accept(old, new))
        + usize::from(event_accept(new, new))
        + usize::from(event_accept(&altered_equal, new));
    let local = usize::from(validate_local(old).is_ok())
        + usize::from(validate_local(new).is_ok())
        + usize::from(validate_local(&altered_equal).is_ok());
    (local, accepted)
}
