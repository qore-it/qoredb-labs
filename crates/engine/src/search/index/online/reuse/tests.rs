use crate::search::{TextBatch, analysis_count};
use crate::{
    CommitRequest, Cut, Mutation, Operation, PageLimits, SearchOptions, SearchPath, SearchSelector,
    Selector, Store, StoreOptions, TextProgress, backup,
};
use std::path::{Path, PathBuf};

fn req(id: &str, entity: &str, operation: Operation, time: i64) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: vec![Mutation {
            entity: entity.into(),
            event_time: Some(time),
            operation,
        }],
    }
}

fn put(id: &str, entity: &str, text: &str, time: i64) -> CommitRequest {
    let payload = text.into();
    req(id, entity, Operation::Put { payload }, time)
}

fn deleted(id: &str, entity: &str, time: i64) -> CommitRequest {
    let reason = "red".into();
    req(id, entity, Operation::Delete { reason }, time)
}

fn restored(id: &str, entity: &str, text: &str, time: i64) -> CommitRequest {
    let payload = text.into();
    req(id, entity, Operation::Restore { payload }, time)
}

fn fresh() -> (tempfile::TempDir, PathBuf, Store) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("db");
    let store = Store::create(&root, StoreOptions::default()).unwrap();
    (dir, root, store)
}

fn reopen(root: &Path) -> Store {
    Store::open(root, StoreOptions::default()).unwrap()
}

fn behind() -> (tempfile::TempDir, PathBuf, Store) {
    let (dir, root, mut store) = fresh();
    store.commit(&put("seed", "seed", "red", 1)).unwrap();
    store.commit(&put("pending", "pending", "red", 2)).unwrap();
    let p = store.index_text(Some(1)).unwrap();
    assert_eq!((p.through, p.head), (1, 2));
    (dir, root, store)
}

type State = (u64, u64, Option<TextProgress>);

fn checked(store: &Store) -> State {
    let info = store.info().unwrap();
    (info.head, info.events, store.text_progress().unwrap())
}

fn reopened(root: &Path, expected: State) -> Store {
    let store = reopen(root);
    assert_eq!(checked(&store), expected);
    store
}

fn install_checked(batch: TextBatch, store: &mut Store) -> crate::Result<()> {
    let before = analysis_count();
    let result = batch.install(store);
    assert_eq!(analysis_count(), before);
    result
}

fn install(batch: TextBatch, store: &mut Store) {
    install_checked(batch, store).unwrap();
}

fn opts(selector: SearchSelector, scan: bool) -> SearchOptions {
    SearchOptions {
        selector,
        scan,
        rows: 128,
        ..Default::default()
    }
}

fn check_cut(store: &Store, cut: Cut, term: &str, indexed: bool) {
    for selector in [SearchSelector::All, SearchSelector::One(Selector::Latest)] {
        let got = store.search(cut, term, &opts(selector, false)).unwrap();
        let scan = store.search(cut, term, &opts(selector, true)).unwrap();
        assert_eq!(
            got.path,
            [SearchPath::Scan, SearchPath::Index][indexed as usize]
        );
        assert_eq!(scan.path, SearchPath::Scan);
        assert_eq!(got.items, scan.items);
        assert_eq!(got.total_hits, scan.total_hits);
        assert_eq!(got.documents, scan.documents);
        assert_eq!(got.tokens, scan.tokens);
        assert_eq!(got.next, scan.next);
    }
}

fn check_cuts(store: &Store, seqs: &[u64], terms: &[&str], through: u64) {
    for &seq in seqs {
        let cut = store.pin(Some(seq)).unwrap();
        for term in terms {
            check_cut(store, cut, term, seq <= through);
        }
    }
}

fn audit(store: &Store, cut: Cut) {
    let mut after = 0;
    loop {
        let page = store.audit_page(cut, after, PageLimits::default()).unwrap();
        after += page.transactions as u64;
        if page.next.is_none() {
            break;
        }
        assert_eq!(page.next, Some(after));
        assert!(page.transactions > 0);
    }
    assert_eq!(after, cut.sequence);
}

fn seed_many(root: &Path, pending: u64) -> Store {
    let mut store = Store::create(root, StoreOptions::default()).unwrap();
    store.commit(&put("seed", "seed", "red", 1)).unwrap();
    for i in 0..pending {
        let seq = i + 2;
        let (id, entity) = (format!("req-{seq}"), format!("doc-{seq}"));
        store.commit(&put(&id, &entity, "red", seq as i64)).unwrap();
    }
    let p = store.index_text(Some(1)).unwrap();
    assert_eq!((p.through, p.head), (1, 1 + pending));
    store
}

fn twins(a: &Store, b: &Store) {
    let (ia, ib) = (a.info().unwrap(), b.info().unwrap());
    assert_eq!((ia.store_id, ia.head), (ib.store_id, ib.head));
    assert_eq!(a.text_progress().unwrap(), b.text_progress().unwrap());
}

struct Copies {
    dir: tempfile::TempDir,
    package: PathBuf,
}

impl Copies {
    fn new(seed: impl FnOnce(&mut Store)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("seed");
        seed(&mut Store::create(&source, StoreOptions::default()).unwrap());
        let package = dir.path().join("package");
        backup::backup(&source, &package, Default::default()).unwrap();
        Self { dir, package }
    }
    fn open(&self, name: &str) -> (PathBuf, Store) {
        let root = self.dir.path().join(name);
        backup::restore(&self.package, &root, Default::default()).unwrap();
        (root.clone(), reopen(&root))
    }
}

#[test]
fn missing_extension_keeps_the_safe_original() {
    let (_dir, _root, mut store) = behind();
    let mut batch = TextBatch::reuse_prefix(&store).unwrap();
    let staged = batch.staged_size();
    assert_eq!(batch.transactions(), 1);
    assert_eq!(batch.extend_once(&store).unwrap(), 2);
    assert_eq!(batch.transactions(), 1);
    assert_eq!(batch.staged_size(), staged);
    install(batch, &mut store);
    let p = store.text_progress().unwrap().unwrap();
    assert_eq!((p.through, p.head, p.complete, p.versions), (2, 2, true, 2));
    check_cuts(&store, &[0, 1, 2], &["red"], p.through);
    audit(&store, store.pin(None).unwrap());
}

#[test]
fn exactly_sixteen_pending_transactions_close_with_the_extension() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = seed_many(&dir.path().join("db"), 15);
    let mut batch = TextBatch::reuse_prefix(&store).unwrap();
    store.commit(&put("last", "doc-17", "red", 17)).unwrap();
    assert_eq!(batch.extend_once(&store).unwrap(), 17);
    assert_eq!(batch.transactions(), 16);
    install(batch, &mut store);
    assert!(store.text_progress().unwrap().unwrap().complete);
    check_cuts(&store, &[16, 17], &["red"], 17);
    audit(&store, store.pin(None).unwrap());
}

#[test]
fn extension_stops_at_sixteen_transactions_and_refuses_a_second_call() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("db");
    let mut store = seed_many(&root, 15);
    let mut batch = TextBatch::reuse_prefix(&store).unwrap();
    let before = batch.staged_size();
    store.commit(&put("extra-17", "doc-17", "red", 17)).unwrap();
    store.commit(&put("extra-18", "doc-18", "red", 18)).unwrap();
    assert_eq!(batch.extend_once(&store).unwrap(), 18);
    assert_eq!(batch.transactions(), 16);
    let staged = batch.staged_size();
    assert_eq!((staged.0 - before.0, staged.1 - before.1), (1, 1));
    let state = checked(&store);
    assert!(batch.extend_once(&store).is_err());
    assert_eq!(batch.staged_size(), staged);
    assert_eq!(checked(&store), state);
    install(batch, &mut store);
    let p = store.text_progress().unwrap().unwrap();
    assert_eq!((p.through, p.head, p.complete), (17, 18, false));
    check_cuts(&store, &[0, 1, 16, 17, 18], &["red"], p.through);
    let next = TextBatch::reuse_prefix(&store).unwrap();
    install(next, &mut store);
    let p = store.text_progress().unwrap().unwrap();
    assert_eq!((p.through, p.head, p.complete), (18, 18, true));
    check_cuts(&store, &[17, 18], &["red"], p.through);
    audit(&store, store.pin(None).unwrap());
}

#[test]
fn incomplete_original_never_skips_unread_transactions() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("db");
    let mut store = seed_many(&root, 18);
    let mut batch = TextBatch::reuse_prefix(&store).unwrap();
    assert_eq!(batch.transactions(), 16);
    let staged = batch.staged_size();
    store.commit(&put("extra-20", "doc-20", "red", 20)).unwrap();
    assert_eq!(batch.extend_once(&store).unwrap(), 20);
    assert_eq!(batch.staged_size(), staged);
    install(batch, &mut store);
    let p = store.text_progress().unwrap().unwrap();
    assert_eq!((p.through, p.head, p.complete), (17, 20, false));
    check_cuts(&store, &[0, 1, 16, 17, 18, 19, 20], &["red"], p.through);
    audit(&store, store.pin(None).unwrap());
    let rest = TextBatch::reuse_prefix(&store).unwrap();
    assert_eq!(rest.transactions(), 3);
    install(rest, &mut store);
    let p = store.text_progress().unwrap().unwrap();
    assert_eq!((p.through, p.head, p.complete), (20, 20, true));
    check_cuts(&store, &[17, 18, 19, 20], &["red"], p.through);
    audit(&store, store.pin(None).unwrap());
}

#[test]
fn changed_prior_is_rejected_even_on_the_same_open_backend() {
    let (_dir, root, mut store) = behind();
    let mut early = TextBatch::reuse_prefix(&store).unwrap();
    let mut ready = TextBatch::reuse_prefix(&store).unwrap();
    store.commit(&put("third", "c", "green", 3)).unwrap();
    assert_eq!(ready.extend_once(&store).unwrap(), 3);
    assert_eq!(store.index_text(Some(1)).unwrap().through, 2);
    let state = checked(&store);
    assert!(early.extend_once(&store).is_err());
    assert!(install_checked(ready, &mut store).is_err());
    assert_eq!(checked(&store), state);
    drop(store);
    let store = reopened(&root, state);
    check_cuts(&store, &[1, 2, 3], &["green", "red"], 2);
    audit(&store, store.pin(None).unwrap());
}

#[test]
fn restored_twins_cannot_exchange_updates_even_with_equal_heads() {
    let copies = Copies::new(|store| {
        store.commit(&put("seed", "a", "red", 1)).unwrap();
        store.commit(&put("second", "b", "blue", 2)).unwrap();
        assert_eq!(store.index_text(Some(1)).unwrap().through, 1);
    });
    let (_root_a, mut a) = copies.open("a");
    let (root_b, mut b) = copies.open("b");
    a.commit(&put("third", "diverge", "alpha red", 3)).unwrap();
    b.commit(&put("third", "diverge", "beta blue", 3)).unwrap();
    twins(&a, &b);
    let mut batch = TextBatch::reuse_prefix(&a).unwrap();
    assert_eq!(batch.transactions(), 2);
    let staged = batch.staged_size();
    b.commit(&put("fourth", "common", "green", 4)).unwrap();
    let state_b = checked(&b);
    assert!(batch.extend_once(&b).is_err());
    assert_eq!(batch.staged_size(), staged);
    drop(b);
    let mut b = reopened(&root_b, state_b);
    let mut staged_batch = TextBatch::reuse_prefix(&a).unwrap();
    a.commit(&put("fourth", "common", "green", 4)).unwrap();
    assert_eq!(staged_batch.extend_once(&a).unwrap(), 4);
    assert_eq!(staged_batch.transactions(), 3);
    twins(&a, &b);
    let before = checked(&b);
    assert!(install_checked(staged_batch, &mut b).is_err());
    drop((a, b));
    let b = reopened(&root_b, before);
    check_cuts(&b, &[0, 1, 4], &["alpha", "beta", "red"], 1);
    audit(&b, b.pin(None).unwrap());
}

#[test]
fn cross_store_close_reopen_and_stale_handles_stay_safe() {
    let (_dir_a, _root_a, a) = behind();
    let mut batch = TextBatch::reuse_prefix(&a).unwrap();
    let staged = batch.staged_size();
    let (_dir_b, root_b, mut b) = fresh();
    b.commit(&put("other", "other", "red", 1)).unwrap();
    b.index_text(Some(1)).unwrap();
    let state_b = checked(&b);
    assert!(batch.extend_once(&b).is_err());
    assert_eq!(batch.staged_size(), staged);
    drop(b);
    let mut b = reopened(&root_b, state_b);
    assert!(install_checked(batch, &mut b).is_err());
    drop(b);
    reopened(&root_b, state_b);
    let (_dir_c, root_c, c) = behind();
    let mut batch = TextBatch::reuse_prefix(&c).unwrap();
    drop(c);
    let mut c = reopen(&root_c);
    c.commit(&put("after", "after", "red", 3)).unwrap();
    let state_c = checked(&c);
    assert!(batch.extend_once(&c).is_err());
    assert!(install_checked(batch, &mut c).is_err());
    drop(c);
    let mut c = reopened(&root_c, state_c);
    let fresh = TextBatch::reuse_prefix(&c).unwrap();
    install(fresh, &mut c);
    let p = c.text_progress().unwrap().unwrap();
    assert_eq!((p.through, p.head, p.complete), (3, 3, true));
    check_cuts(&c, &[0, 1, 2, 3], &["red"], p.through);
    audit(&c, c.pin(None).unwrap());
    let (_dir_d, root_d, d) = behind();
    let stale = TextBatch::reuse_prefix(&d).unwrap();
    drop(d);
    let mut d = reopen(&root_d);
    assert!(d.index_text(None).unwrap().complete);
    let state_d = checked(&d);
    assert!(install_checked(stale, &mut d).is_err());
    drop(d);
    let d = reopened(&root_d, state_d);
    check_cut(&d, d.pin(Some(2)).unwrap(), "red", true);
}

#[test]
fn same_entity_versions_delete_restore_and_exact_retries() {
    let (_dir, root, mut store) = fresh();
    let (r1, r2) = (
        put("req1", "same", "red apple", 1),
        put("req2", "same", "blue red", 2),
    );
    let (r3, r4) = (
        deleted("req3", "same", 3),
        restored("req4", "same", "green red", 4),
    );
    store.commit(&r1).unwrap();
    let ack2 = store.commit(&r2).unwrap();
    assert_eq!(store.index_text(Some(1)).unwrap().head, 2);
    let mut batch = TextBatch::reuse_prefix(&store).unwrap();
    assert_eq!(batch.transactions(), 1);
    let before = batch.staged_size();
    let ack3 = store.commit(&r3).unwrap();
    let ack4 = store.commit(&r4).unwrap();
    assert_eq!(store.commit(&r2).unwrap(), ack2);
    assert_eq!(store.commit(&r4).unwrap(), ack4);
    let info = store.info().unwrap();
    assert_eq!((info.head, info.events), (4, 4));
    let ack5 = store.commit(&put("req5", "same", "blue", 5)).unwrap();
    assert_eq!(ack5.sequence, 5);
    assert_eq!(store.commit(&r3).unwrap(), ack3);
    assert_eq!(batch.extend_once(&store).unwrap(), 5);
    assert_eq!(batch.transactions(), 4);
    let staged = batch.staged_size();
    assert_eq!((staged.0 - before.0, staged.1 - before.1), (3, 3));
    install(batch, &mut store);
    let p = store.text_progress().unwrap().unwrap();
    assert_eq!((p.through, p.head, p.complete, p.versions), (5, 5, true, 5));
    assert_eq!(p.postings, 7);
    let info = store.info().unwrap();
    assert_eq!(store.commit(&r2).unwrap(), ack2);
    assert_eq!(store.info().unwrap(), info);
    let terms = ["red", "blue", "green", "missing"];
    check_cuts(&store, &[0, 1, 2, 3, 4, 5], &terms, 5);
    audit(&store, store.pin(None).unwrap());
    drop(store);
    let store = reopen(&root);
    assert_eq!(store.info().unwrap(), info);
    check_cuts(&store, &[0, 1, 2, 3, 4, 5], &["red", "blue"], 5);
    audit(&store, store.pin(None).unwrap());
}

#[test]
fn truncated_transaction_cannot_be_installed_behind_another_publication() {
    let (_dir, _, mut store) = behind();
    let mut batch = TextBatch::reuse_prefix(&store).unwrap();
    let mut group = put("multi", "x", "red", 3);
    group
        .mutations
        .push(put("multi", "y", "blue", 3).mutations.remove(0));
    store.commit(&group).unwrap();
    batch.extend_once(&store).unwrap();
    store.commit(&put("after", "z", "green", 4)).unwrap();
    batch.groups[1].1.pop().unwrap();
    let state = checked(&store);
    assert!(install_checked(batch, &mut store).is_err());
    assert_eq!(checked(&store), state);
    audit(&store, store.pin(None).unwrap());
}

#[test]
fn forged_group_order_is_rejected_without_progress() {
    let (_dir, root, mut store) = fresh();
    store.commit(&put("seed", "seed", "red", 1)).unwrap();
    store.commit(&put("two", "two", "red", 2)).unwrap();
    store.commit(&put("three", "three", "red", 3)).unwrap();
    assert_eq!(store.index_text(Some(1)).unwrap().through, 1);
    let mut batch = TextBatch::reuse_prefix(&store).unwrap();
    assert_eq!(batch.transactions(), 2);
    batch.groups.swap(0, 1);
    let state = checked(&store);
    assert!(install_checked(batch, &mut store).is_err());
    drop(store);
    let store = reopened(&root, state);
    check_cuts(&store, &[0, 1], &["red"], 1);
    check_cut(&store, store.pin(Some(3)).unwrap(), "red", false);
    audit(&store, store.pin(None).unwrap());
}

#[test]
fn repeated_late_publication_stays_legal_then_quietly_converges() {
    let (_dir, root, mut store) = behind();
    for turn in 0..32u64 {
        let mut batch = TextBatch::reuse_prefix(&store).unwrap();
        assert_eq!(batch.transactions(), 1);
        let early = format!("early-{turn}");
        store
            .commit(&put(&early, &early, "red", turn as i64))
            .unwrap();
        let head = store.info().unwrap().head;
        assert_eq!(batch.extend_once(&store).unwrap(), head);
        assert_eq!(batch.staged_size(), (2, 2));
        let (id, entity) = (format!("late-{turn}"), format!("late/{turn}"));
        let request = put(&id, &entity, "red", (turn + 3) as i64);
        assert_eq!(store.commit(&request).unwrap().sequence, head + 1);
        let info = store.info().unwrap();
        install(batch, &mut store);
        assert_eq!(store.info().unwrap(), info);
        let p = store.text_progress().unwrap().unwrap();
        assert_eq!((p.through, p.head, p.complete), (head, head + 1, false));
        check_cut(&store, store.pin(Some(head)).unwrap(), "red", true);
        check_cuts(&store, &[head + 1], &["red"], head);
    }
    let mut quiet = TextBatch::reuse_prefix(&store).unwrap();
    let staged = quiet.staged_size();
    assert_eq!(quiet.extend_once(&store).unwrap(), 66);
    assert_eq!(quiet.staged_size(), staged);
    install(quiet, &mut store);
    let p = store.text_progress().unwrap().unwrap();
    assert_eq!((p.through, p.head, p.complete), (66, 66, true));
    assert_eq!(p.versions, 66);
    check_cuts(&store, &[0, 1, 2, 16, 17, 31, 65, 66], &["red"], p.through);
    audit(&store, store.pin(None).unwrap());
    drop(store);
    let store = reopen(&root);
    assert_eq!(store.text_progress().unwrap().unwrap(), p);
    check_cuts(&store, &[65, 66], &["red"], p.through);
    audit(&store, store.pin(None).unwrap());
}
