use super::fixture::{Fixture, copy_package, feed_digest, page, subscriber, verify_package};
use super::wire::{
    Binding, Costs, POINTER_SCHEMA, Refusal, SELECTOR_SCHEMA, StateFile, load_binding,
    package_path, pointer_path, read_optional_binding, selector_path, state_file, write_and_sync,
};
use qoredb::backup::{BackupOptions, Report, restore};
use qoredb::{
    Delivery, Store, StoreInfo, StoreOptions, Subscriber, SubscriptionStatus, TransactionOutcome,
};
use std::fs;
use std::path::{Path, PathBuf};

pub struct Opened {
    pub store: Store,
    pub binding: Binding,
    pub report: Report,
}

pub fn select_local(root: &Path, costs: &mut Costs) -> Result<Binding, Refusal> {
    let selector = load_binding(&selector_path(root), SELECTOR_SCHEMA)?;
    if let Some(local) = read_optional_binding(&pointer_path(root), POINTER_SCHEMA)? {
        if local.store_id != selector.store_id || local.cut != selector.cut {
            return Err("mixed");
        }
        if local.generation < selector.generation {
            return Err("stale-local");
        }
        if local.generation > selector.generation {
            return Err("unselected-local");
        }
        if local.package_sha256 != selector.package_sha256 {
            return Err("mixed");
        }
    }
    verify_binding(root, &selector, costs)?;
    Ok(selector)
}

pub fn verify_binding(root: &Path, selector: &Binding, costs: &mut Costs) -> Result<(), Refusal> {
    let package = package_path(root, selector.generation);
    if !package.is_dir() {
        return Err("missing");
    }
    let report = verify_package(&package, costs)?;
    if report.store.store_id != selector.store_id
        || report.store.store_id != selector.cut.store_id
        || report.store.head != selector.cut.sequence
    {
        return Err("mixed");
    }
    if report.sha256 != selector.package_sha256 {
        return Err("mixed");
    }
    Ok(())
}

pub fn recover(root: &Path, name: &str, costs: &mut Costs) -> Result<Opened, Refusal> {
    let binding = select_local(root, costs)?;
    let destination = root.join(format!("recovered-{name}"));
    let report = match restore(
        &package_path(root, binding.generation),
        &destination,
        BackupOptions::default(),
    ) {
        Ok(report) => report,
        Err(_) => return Err("restore"),
    };
    costs.restores += 1;
    costs.restored_bytes += report.physical_bytes;
    if report.sha256 != binding.package_sha256
        || report.store.store_id != binding.store_id
        || report.store.head != binding.cut.sequence
    {
        return Err("mixed");
    }
    let store = Store::open(&destination, StoreOptions::default()).map_err(|_| "open")?;
    Ok(Opened {
        store,
        binding,
        report,
    })
}

pub struct Observed {
    pub info: StoreInfo,
    pub feed_sha256: String,
    pub outcomes: Vec<Option<TransactionOutcome>>,
    pub status: SubscriptionStatus,
    pub delivery: Delivery,
}

pub fn observe_restored(store: &Store, fixture: &Fixture) -> Observed {
    let info = store.info().unwrap();
    let feed_sha256 = feed_digest(store);
    let outcomes = fixture
        .outcome_checks
        .iter()
        .map(|id| store.outcome(id).unwrap())
        .collect::<Vec<_>>();
    let worker: Subscriber = subscriber(store);
    let status = worker.status().unwrap();
    let delivery = worker.poll(page(2)).unwrap();
    Observed {
        info,
        feed_sha256,
        outcomes,
        status,
        delivery,
    }
}

pub fn scratch(root: &Path, name: &str, fixture: &Fixture, packages: [bool; 2]) -> PathBuf {
    let ws = root.join(name);
    for dir in ["packages", "local", "selector", "leases", "state"] {
        fs::create_dir_all(ws.join(dir)).unwrap();
    }
    for (generation, present) in packages.iter().enumerate() {
        if *present {
            copy_package(
                &package_path(&fixture.root, generation as u64),
                &package_path(&ws, generation as u64),
            );
        }
    }
    ws
}

pub fn init_state(
    ws: &Path,
    selector: Option<&Binding>,
    local: Option<&Binding>,
    costs: &mut Costs,
) {
    if let Some(binding) = local {
        let dir = ws.join("local");
        fs::create_dir_all(&dir).unwrap();
        let bytes = serde_json::to_vec(&state_file(binding, POINTER_SCHEMA)).unwrap();
        write_and_sync(
            &pointer_path(ws),
            &dir.join(".pointer.tmp"),
            &dir,
            &bytes,
            costs,
        );
    }
    if let Some(binding) = selector {
        let dir = ws.join("selector");
        fs::create_dir_all(&dir).unwrap();
        let bytes = serde_json::to_vec(&state_file(binding, SELECTOR_SCHEMA)).unwrap();
        write_and_sync(
            &selector_path(ws),
            &dir.join(".selection.tmp"),
            &dir,
            &bytes,
            costs,
        );
    }
}

pub struct RefusalSummary {
    pub controls: usize,
    pub local_absent_accepts: usize,
    pub recovery_refusals: usize,
}

pub fn refusal_controls(root: &Path, fixture: &Fixture, costs: &mut Costs) -> RefusalSummary {
    let [b0, b1] = &fixture.bindings;
    let mut controls = 0usize;
    let mut local_absent_accepts = 0usize;
    let mut recovery_refusals = 0usize;
    macro_rules! expect {
        ($ws:expr, $want:expr) => {{
            assert_eq!(select_local($ws, costs).err(), Some($want));
            controls += 1;
        }};
    }

    let ws = scratch(root, "ref-missing-selector", fixture, [true, true]);
    init_state(&ws, Some(b0), Some(b0), costs);
    fs::remove_file(selector_path(&ws)).unwrap();
    expect!(&ws, "missing");
    let dest = ws.join("recovered-missing");
    assert_eq!(recover(&ws, "missing", costs).err(), Some("missing"));
    assert!(!dest.exists());
    recovery_refusals += 1;

    let ws = scratch(root, "ref-local-absent", fixture, [true, true]);
    init_state(&ws, Some(b0), None, costs);
    assert_eq!(select_local(&ws, costs).unwrap(), *b0);
    assert!(!pointer_path(&ws).exists());
    local_absent_accepts += 1;

    let ws = scratch(root, "ref-damaged-selector", fixture, [true, true]);
    init_state(&ws, Some(b0), Some(b0), costs);
    fs::write(selector_path(&ws), b"{broken").unwrap();
    expect!(&ws, "decode");

    let ws = scratch(root, "ref-damaged-pointer", fixture, [true, true]);
    init_state(&ws, Some(b0), Some(b0), costs);
    fs::write(pointer_path(&ws), b"not-json").unwrap();
    expect!(&ws, "decode");

    let ws = scratch(root, "ref-bad-schema", fixture, [true, true]);
    init_state(&ws, Some(b0), Some(b0), costs);
    let mut bad = StateFile::named(b0, SELECTOR_SCHEMA);
    bad.schema = "wrong".into();
    fs::write(selector_path(&ws), serde_json::to_vec(&bad).unwrap()).unwrap();
    expect!(&ws, "schema");

    let ws = scratch(root, "ref-mixed-selector", fixture, [true, true]);
    init_state(&ws, Some(b0), Some(b0), costs);
    let mut mixed = StateFile::named(b0, SELECTOR_SCHEMA);
    mixed.store_id = qoredb::StoreId([7; 16]);
    fs::write(selector_path(&ws), serde_json::to_vec(&mixed).unwrap()).unwrap();
    expect!(&ws, "mixed");

    let ws = scratch(root, "ref-wrong-digest", fixture, [true, true]);
    init_state(&ws, Some(b0), Some(b0), costs);
    let mut wrong = StateFile::named(b0, SELECTOR_SCHEMA);
    wrong.package_sha256 = "00".repeat(32);
    fs::write(selector_path(&ws), serde_json::to_vec(&wrong).unwrap()).unwrap();
    expect!(&ws, "mixed");

    let ws = scratch(root, "ref-stale-local", fixture, [true, true]);
    init_state(&ws, Some(b1), Some(b0), costs);
    expect!(&ws, "stale-local");

    let ws = scratch(root, "ref-local-ahead", fixture, [true, true]);
    init_state(&ws, Some(b0), Some(b1), costs);
    expect!(&ws, "unselected-local");

    let ws = scratch(root, "ref-local-mixed", fixture, [true, true]);
    init_state(&ws, Some(b1), Some(b1), costs);
    let mut local = StateFile::named(b1, POINTER_SCHEMA);
    local.package_sha256 = "11".repeat(32);
    fs::write(pointer_path(&ws), serde_json::to_vec(&local).unwrap()).unwrap();
    expect!(&ws, "mixed");

    let ws = scratch(root, "ref-missing-package", fixture, [true, false]);
    init_state(&ws, Some(b1), Some(b1), costs);
    expect!(&ws, "missing");

    let ws = scratch(root, "ref-wrong-cut", fixture, [true, true]);
    let mut wrong_cut = b0.clone();
    wrong_cut.cut.sequence += 1;
    init_state(&ws, Some(&wrong_cut), Some(b0), costs);
    expect!(&ws, "mixed");

    let ws = scratch(root, "ref-damaged-payload", fixture, [true, true]);
    init_state(&ws, Some(b1), Some(b1), costs);
    let payload = package_path(&ws, 1).join("store.qdb");
    let mut bytes = fs::read(&payload).unwrap();
    let len = bytes.len();
    bytes[len / 2] ^= 0x5a;
    fs::write(&payload, bytes).unwrap();
    expect!(&ws, "damaged");

    let ws = scratch(root, "ref-damaged-manifest", fixture, [true, true]);
    init_state(&ws, Some(b1), Some(b1), costs);
    fs::write(package_path(&ws, 1).join("manifest.json"), b"{bad").unwrap();
    expect!(&ws, "damaged");

    let ws = scratch(root, "ref-swapped-package", fixture, [true, true]);
    init_state(&ws, Some(b1), Some(b1), costs);
    let pkg1 = package_path(&ws, 1);
    fs::remove_dir_all(&pkg1).unwrap();
    copy_package(&package_path(&ws, 0), &pkg1);
    expect!(&ws, "mixed");

    let ws = scratch(root, "ref-swapped-schema", fixture, [true, true]);
    init_state(&ws, Some(b0), Some(b0), costs);
    let wrong_schema = state_file(b0, POINTER_SCHEMA);
    fs::write(
        selector_path(&ws),
        serde_json::to_vec(&wrong_schema).unwrap(),
    )
    .unwrap();
    expect!(&ws, "schema");

    RefusalSummary {
        controls,
        local_absent_accepts,
        recovery_refusals,
    }
}
