use super::wire::{
    Binding, Costs, Refusal, digest_json, package_path, pointer_path, selector_path, state_file,
    sync_dir, write_and_sync,
};
use qoredb::backup::{BackupOptions, Report, backup, verify};
use qoredb::{
    CommitRequest, Condition, Cut, Delivery, Mutation, Operation, PageLimits, Store, StoreInfo,
    StoreOptions, Subscriber, SubscriptionStatus, Transaction, TransactionOutcome,
    TransactionRequest, TransactionStatus,
};
use std::fs;
use std::path::{Path, PathBuf};

pub const CONSUMER: &str = "ledger";
pub const SHARED_DECISION: &str = "dec-shared";
pub const PRESENT_DECISIONS: [&str; 2] = ["dec-after-a-1", "dec-after-a-2"];
pub const MAX_INTERVENING: usize = 8;

pub fn put(entity: &str, payload: &str, time: i64) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(time),
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

pub fn commit_req(id: &str, mutations: Vec<Mutation>) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations,
    }
}

pub fn read_only(id: &str) -> TransactionRequest {
    TransactionRequest {
        request_id: id.into(),
        conditions: vec![Condition::Head {}],
        mutations: Vec::new(),
    }
}

pub fn subscriber(store: &Store) -> Subscriber {
    store.subscriber(CONSUMER).unwrap()
}

pub fn page(rows: usize) -> PageLimits {
    PageLimits {
        rows,
        ..Default::default()
    }
}

pub fn feed_of(store: &Store) -> Vec<Transaction> {
    let cut = store.pin(None).unwrap();
    let mut items = Vec::new();
    let mut after = 0u64;
    loop {
        let page = store.feed(cut, after, PageLimits::default()).unwrap();
        items.extend(page.items);
        match page.next {
            Some(next) if next > after => after = next,
            Some(_) => unreachable!(),
            None => break,
        }
    }
    items
}

pub fn feed_digest(store: &Store) -> String {
    digest_json(&feed_of(store))
}

pub fn verify_package(package: &Path, costs: &mut Costs) -> Result<Report, Refusal> {
    costs.verifications += 1;
    let report = verify(package, BackupOptions::default()).map_err(|_| "damaged")?;
    costs.verified_bytes += report.physical_bytes;
    Ok(report)
}

pub struct Fixture {
    pub root: PathBuf,
    pub bindings: [Binding; 2],
    pub reports: [Report; 2],
    pub feed_sha256: String,
    pub equal_feed: bool,
    pub info_a: StoreInfo,
    pub info_b: StoreInfo,
    pub status_a: SubscriptionStatus,
    pub status_b: SubscriptionStatus,
    pub delivery_a: Delivery,
    pub delivery_b: Delivery,
    pub outcomes_a: Vec<Option<TransactionOutcome>>,
    pub outcomes_b: Vec<Option<TransactionOutcome>>,
    pub outcome_checks: Vec<String>,
    pub intervening_decisions: usize,
}

pub fn build(root: &Path, costs: &mut Costs) -> Fixture {
    let workspace = root.join("workspace");
    for dir in ["packages", "local", "selector", "leases", "state"] {
        fs::create_dir_all(workspace.join(dir)).unwrap();
    }
    let source = root.join("generated");
    let mut store = Store::create(&source, StoreOptions::default()).unwrap();
    store.subscribe(CONSUMER, 0).unwrap();
    store
        .commit(&commit_req("seed", vec![put("doc/a", "alpha", 1)]))
        .unwrap();
    store
        .commit(&commit_req(
            "w-multi",
            vec![put("doc/a", "alpha2", 2), put("doc/b", "beta", 2)],
        ))
        .unwrap();
    store
        .commit(&commit_req("w-third", vec![put("doc/c", "gamma", 3)]))
        .unwrap();
    let base = store.pin(None).unwrap();
    let shared = store.transact(base, &read_only(SHARED_DECISION)).unwrap();
    assert_eq!(shared.status, TransactionStatus::ReadOnly);
    let delivery_a = subscriber(&store).poll(page(2)).unwrap();
    assert_eq!((delivery_a.after, delivery_a.through), (0, 2));
    assert!(delivery_a.token.is_some());
    let info_a = store.info().unwrap();
    let status_a = subscriber(&store).status().unwrap();
    assert_eq!(
        (status_a.acknowledged, status_a.pending_through),
        (0, Some(2))
    );
    let feed_a = feed_digest(&store);
    assert_eq!(feed_a, digest_json(&feed_of(&store)));
    drop(store);
    assert_eq!(
        fs::read_dir(&source)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect::<Vec<_>>(),
        vec![std::ffi::OsString::from("store.qdb")]
    );
    let p0 = package_path(&workspace, 0);
    backup(&source, &p0, BackupOptions::default()).unwrap();
    let mut c0 = Costs::default();
    let report0 = verify_package(&p0, &mut c0).unwrap();
    costs.add(&c0);
    assert_eq!(report0.store, info_a);

    let mut store = Store::open(&source, StoreOptions::default()).unwrap();
    let token_a = delivery_a.token.clone().unwrap();
    assert_eq!(subscriber(&store).ack(&token_a).unwrap().acknowledged, 2);
    let delivery_b = subscriber(&store).poll(page(2)).unwrap();
    assert_eq!((delivery_b.after, delivery_b.through), (2, 3));
    assert!(delivery_b.token.is_some());
    let base = store.pin(None).unwrap();
    let present1 = store
        .transact(base, &read_only(PRESENT_DECISIONS[0]))
        .unwrap();
    let present2 = store
        .transact(base, &read_only(PRESENT_DECISIONS[1]))
        .unwrap();
    assert_eq!(present1.status, TransactionStatus::ReadOnly);
    assert_eq!(present2.status, TransactionStatus::ReadOnly);
    let info_b = store.info().unwrap();
    assert_eq!(
        (info_b.store_id, info_b.head, info_b.events),
        (info_a.store_id, info_a.head, info_a.events)
    );
    assert_eq!((info_a.head, info_a.events), (3, 4));
    let status_b = subscriber(&store).status().unwrap();
    assert_eq!(
        (status_b.acknowledged, status_b.pending_through),
        (2, Some(3))
    );
    let feed_b = feed_digest(&store);
    let equal_feed = feed_a == feed_b;
    assert!(equal_feed);
    let outcome_checks = vec![
        SHARED_DECISION.to_string(),
        PRESENT_DECISIONS[0].to_string(),
        PRESENT_DECISIONS[1].to_string(),
    ];
    let outcomes_a = vec![Some(shared.clone()), None, None];
    let outcomes_b = vec![
        store.outcome(SHARED_DECISION).unwrap(),
        store.outcome(PRESENT_DECISIONS[0]).unwrap(),
        store.outcome(PRESENT_DECISIONS[1]).unwrap(),
    ];
    assert_eq!(outcomes_b[0], Some(shared.clone()));
    assert_eq!(outcomes_b[1], Some(present1));
    assert_eq!(outcomes_b[2], Some(present2));
    drop(store);
    let p1 = package_path(&workspace, 1);
    backup(&source, &p1, BackupOptions::default()).unwrap();
    let mut c1 = Costs::default();
    let report1 = verify_package(&p1, &mut c1).unwrap();
    costs.add(&c1);
    assert_eq!(report1.store, info_b);
    assert_eq!(report0.store.store_id, report1.store.store_id);
    assert_eq!(report0.store.head, report1.store.head);
    assert_eq!(report0.store.events, report1.store.events);
    assert_ne!(report0.sha256, report1.sha256);
    assert_ne!(report0.physical_bytes, 0);
    assert_ne!(report1.physical_bytes, 0);
    let cut = Cut {
        store_id: info_a.store_id,
        sequence: info_a.head,
    };
    let bindings = [
        Binding {
            store_id: info_a.store_id,
            generation: 0,
            cut,
            package_sha256: report0.sha256.clone(),
        },
        Binding {
            store_id: info_a.store_id,
            generation: 1,
            cut,
            package_sha256: report1.sha256.clone(),
        },
    ];
    Fixture {
        root: workspace,
        bindings,
        reports: [report0, report1],
        feed_sha256: feed_a,
        equal_feed,
        info_a,
        info_b,
        status_a,
        status_b,
        delivery_a,
        delivery_b,
        outcomes_a,
        outcomes_b,
        outcome_checks,
        intervening_decisions: 4,
    }
}

pub fn publish_binding(root: &Path, binding: &Binding, costs: &mut Costs) {
    let selector_dir = root.join("selector");
    let local_dir = root.join("local");
    fs::create_dir_all(&selector_dir).unwrap();
    fs::create_dir_all(&local_dir).unwrap();
    let pointer = serde_json::to_vec(&state_file(binding, super::wire::POINTER_SCHEMA)).unwrap();
    let selection = serde_json::to_vec(&state_file(binding, super::wire::SELECTOR_SCHEMA)).unwrap();
    write_and_sync(
        &pointer_path(root),
        &local_dir.join(".pointer.tmp"),
        &local_dir,
        &pointer,
        costs,
    );
    write_and_sync(
        &selector_path(root),
        &selector_dir.join(".selection.tmp"),
        &selector_dir,
        &selection,
        costs,
    );
}

pub fn copy_package(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for name in ["manifest.json", "store.qdb"] {
        let dest = to.join(name);
        fs::copy(from.join(name), &dest).unwrap();
        fs::File::open(dest).unwrap().sync_all().unwrap();
    }
    sync_dir(to);
    sync_dir(to.parent().unwrap());
}
