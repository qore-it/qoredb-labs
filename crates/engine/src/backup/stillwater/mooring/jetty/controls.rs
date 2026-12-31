use super::super::archive::{Gate, Overlay, Tip};
use super::super::{BAD, CACHE, ensure, provision};
use crate::backup::{BackupOptions, Report, restore, verify};
use crate::{CommitRequest, Mutation, Operation, Result, STORE_FILE, Store};
use std::fs;
use std::path::Path;

pub(super) struct Hold {
    pub base: u32,
    pub tail: u32,
    pub latest: u32,
    pub activated: u64,
    pub unchanged: bool,
}

fn small_base(root: &Path) -> Result<Report> {
    let source = root.join("source");
    let mut db = Store::create(&source, CACHE)?;
    db.commit(&CommitRequest {
        request_id: "control/0".into(),
        mutations: vec![Mutation {
            entity: "control/0".into(),
            event_time: Some(0),
            operation: Operation::Put {
                payload: "control base".into(),
            },
        }],
    })?;
    let info = db.info()?;
    drop(db);
    provision(root, info)
}

pub(super) fn run(root: &Path) -> Result<Hold> {
    let control = root.join("controls");
    fs::create_dir(&control)?;
    let base = small_base(&control)?;
    let package = control.join("protected");
    let mut db = Store::open(control.join("source"), CACHE)?;
    let old = db.pin(Some(0))?;
    let mut gate = Gate::new(&control, &base.sha256)?;
    let index = Overlay::new(&control, gate.tip.clone())?;
    let initial = gate.tip.clone();
    let tip1 = gate.submit(&mut db, old, 2, index.cursor.n)?;
    let tip2 = gate.submit(&mut db, old, 2, index.cursor.n)?;
    ensure(tip1.n == 1 && tip2.n == 2 && gate.tip == tip2, BAD)?;
    drop(index);
    drop(db);

    let witness_path = gate.witness.join("latest");
    let row2_path = gate.queue.join("row-2");
    let witness = fs::read(&witness_path)?;
    let row2 = fs::read(&row2_path)?;
    ensure(
        serde_json::from_slice::<Tip>(&witness).map_err(|_| BAD)? == tip2,
        BAD,
    )?;

    let mut latest = 0u32;
    fs::remove_file(&witness_path)?;
    if Overlay::recover(&control, &base.sha256, &tip2).is_err() {
        latest += 1;
    }
    fs::write(&witness_path, &witness)?;
    fs::write(&witness_path, &witness[..witness.len() / 2])?;
    if Overlay::recover(&control, &base.sha256, &tip2).is_err() {
        latest += 1;
    }
    fs::write(&witness_path, &witness)?;
    fs::write(&witness_path, serde_json::to_vec(&tip1).map_err(|_| BAD)?)?;
    if Overlay::recover(&control, &base.sha256, &tip2).is_err() {
        latest += 1;
    }
    fs::write(&witness_path, &witness)?;

    let mut tail = 0u32;
    fs::remove_file(&row2_path)?;
    if Overlay::recover(&control, &base.sha256, &tip2).is_err() {
        tail += 1;
    }
    fs::write(&row2_path, &row2)?;
    fs::write(&row2_path, &row2[..row2.len() - 1])?;
    if Overlay::recover(&control, &base.sha256, &tip2).is_err() {
        tail += 1;
    }
    fs::write(&row2_path, &row2)?;

    let unchanged = {
        let index = Overlay::open(&control)?;
        index.cursor == initial && index.rows == 0
    };
    ensure(unchanged, BAD)?;

    let mut activated = ["recovered", "incoming", "control-out"]
        .iter()
        .filter(|name| control.join(name).exists())
        .count() as u64;

    ensure(verify(&package, BackupOptions::default())? == base, BAD)?;
    let manifest_path = package.join(crate::backup::MANIFEST_FILE);
    let store_path = package.join(STORE_FILE);
    let manifest = fs::read(&manifest_path)?;
    let original_store = fs::read(&store_path)?;
    fs::remove_file(&manifest_path)?;
    let mut base_refusals = 0u32;
    if verify(&package, BackupOptions::default()).is_err() {
        base_refusals += 1;
    }
    fs::write(&manifest_path, &manifest)?;
    ensure(verify(&package, BackupOptions::default())? == base, BAD)?;
    fs::write(&store_path, b"short")?;
    if verify(&package, BackupOptions::default()).is_err() {
        base_refusals += 1;
    }
    let out = control.join("control-out");
    ensure(
        restore(&package, &out, BackupOptions::default()).is_err() && !out.exists(),
        BAD,
    )?;
    for entry in fs::read_dir(&control)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.starts_with(".control-out.qoredb-restore-") {
            activated += 1;
        }
    }
    // Restore the original protected bytes so its retry/hold behavior remains intact.
    fs::write(&store_path, &original_store)?;
    ensure(verify(&package, BackupOptions::default())? == base, BAD)?;
    ensure(
        activated == 0 && base_refusals == 2 && tail == 2 && latest == 3,
        BAD,
    )?;
    Ok(Hold {
        base: base_refusals,
        tail,
        latest,
        activated,
        unchanged,
    })
}
