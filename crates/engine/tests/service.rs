use qoredb::service::{Client, ClientError, PreparedTransaction, Server, ServerOptions};
use qoredb::{
    CommitRequest, Condition, Mutation, Operation, PageLimits, RangeQuery, RangeSelector,
    SearchOptions, SearchPath, SearchSelector, Selector, Store, StoreOptions, TransactionRequest,
    TransactionStatus, VersionId,
};
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

struct Running {
    path: PathBuf,
    _dir: tempfile::TempDir,
    thread: Option<thread::JoinHandle<std::io::Result<()>>>,
}

impl Running {
    fn start(serial: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), Permissions::from_mode(0o700)).unwrap();
        let path = dir.path().join("db.sock");
        let mut db = Store::create(dir.path().join("db"), StoreOptions::default()).unwrap();
        db.index_text(None).unwrap();
        let server = Server::bind(
            db,
            &path,
            ServerOptions {
                serial,
                ..Default::default()
            },
        )
        .unwrap();
        let thread = thread::spawn(move || server.run());
        Self {
            path,
            _dir: dir,
            thread: Some(thread),
        }
    }

    fn client(&self) -> Client {
        Client::connect_with_timeout(&self.path, Duration::from_secs(8)).unwrap()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(handle) = self.thread.take() {
            if let Ok(mut client) = Client::connect_with_timeout(&self.path, Duration::from_secs(3))
            {
                let _ = client.shutdown();
            }
            if !thread::panicking() {
                handle.join().unwrap().unwrap();
                assert!(!self.path.exists());
            }
        }
    }
}

fn put(key: &str, value: &str, time: i64) -> Mutation {
    Mutation {
        entity: key.into(),
        event_time: Some(time),
        operation: Operation::Put {
            payload: value.into(),
        },
    }
}

fn request(id: &str, key: &str, value: &str, time: i64) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: vec![put(key, value, time)],
    }
}

#[test]
fn two_clients_interleave_with_a_guarded_session_and_retry_a_detached_intent() {
    for serial in [false, true] {
        let server = Running::start(serial);
        let mut a = server.client();
        let mut b = server.client();
        a.commit(&request("create", "a", "before", 5)).unwrap();
        let mut tx = a.begin_transaction("first").unwrap();
        let value = tx.point("a", Selector::Latest).unwrap().unwrap();
        assert_eq!(value.operation.payload(), Some("before"));
        b.commit(&request("different", "b", "new", 6)).unwrap();
        tx.write(put("c", value.operation.payload().unwrap(), 9))
            .unwrap();
        let plan = tx.prepare().unwrap();
        assert_eq!(
            plan.request.conditions,
            [Condition::Unchanged { entity: "a".into() }]
        );
        assert_eq!(plan.base.sequence, 1);
        let saved = serde_json::to_vec(&plan).unwrap();
        let decision = plan.commit(&mut a).unwrap();
        assert_eq!(decision.sequence, Some(3));
        let mut fresh = a.reconnect(&server.path).unwrap();
        let restored: PreparedTransaction = serde_json::from_slice(&saved).unwrap();
        assert_eq!(restored.commit(&mut fresh).unwrap(), decision);
        assert_eq!(b.outcome("first").unwrap().unwrap(), decision);
        let mut changed = restored;
        changed.request.mutations[0] = put("c", "different", 9);
        assert!(
            matches!(changed.commit(&mut fresh),Err(ClientError::Remote(e)) if e.code=="request_conflict")
        );
        let mut tx = b.begin_transaction("blocked").unwrap();
        let query = RangeQuery {
            prefix: Some("order/".into()),
            contains: Some("red".into()),
            ..Default::default()
        };
        let empty = tx.range(&query, None, PageLimits::default()).unwrap();
        assert!(empty.items.is_empty());
        a.commit(&request("win", "order/1", "blue", 10)).unwrap();
        tx.write(put("order/2", "red", 11)).unwrap();
        let conflict = tx.commit().unwrap();
        assert_eq!(conflict.status, TransactionStatus::Conflict);
        assert_eq!(a.outcome("blocked").unwrap(), Some(conflict));
        let mut ranked = b.begin_transaction("ranking").unwrap();
        assert_eq!(
            ranked
                .search("blue", &SearchOptions::default())
                .unwrap()
                .total_hits,
            1
        );
        a.commit(&request("unrelated", "other", "green", 7))
            .unwrap();
        assert_eq!(ranked.commit().unwrap().status, TransactionStatus::Conflict);
        let mut read_only = b.begin_transaction("readonly").unwrap();
        read_only.require(Condition::Head {}).unwrap();
        assert_eq!(
            read_only.commit().unwrap().status,
            TransactionStatus::ReadOnly
        );
        assert_eq!(a.info().unwrap().head, 5);
    }
}

#[test]
fn typed_pages_pins_branch_isolation_and_ranked_indexes_round_trip() {
    let server = Running::start(false);
    let mut client = server.client();
    client
        .commit(&request("initial", "k", "before", 20))
        .unwrap();
    let parent = client.pin("main", None).unwrap();
    let fork = client.fork("draft", &parent).unwrap();
    client.commit(&request("change", "k", "after", 10)).unwrap();
    let base = client.pin("draft", None).unwrap();
    let request = TransactionRequest {
        request_id: "change".into(),
        conditions: vec![],
        mutations: vec![put("k", "draft", 20)],
    };
    let outcome = client.branch_transact(&base, &request).unwrap();
    assert_eq!(outcome.branch_id, fork.branch_id);
    assert_eq!(
        client.branch_outcome("draft", "change").unwrap(),
        Some(outcome)
    );
    let main = client.pin("main", None).unwrap();
    let draft = client.pin("draft", None).unwrap();
    assert_eq!(
        client
            .branches(None, 5)
            .unwrap()
            .inventory
            .branch_transactions,
        1
    );
    assert_eq!(main.sequence, draft.sequence);
    let at = Selector::EventTime(20);
    assert_eq!(
        client
            .point(&main, "k", at)
            .unwrap()
            .unwrap()
            .version
            .operation
            .payload(),
        Some("before")
    );
    assert_eq!(
        client.point(&draft, "k", at).unwrap().unwrap().origin,
        "draft"
    );
    let exact = Selector::Exact(VersionId {
        transaction: 2,
        ordinal: 0,
    });
    assert!(client.point(&parent, "k", exact).unwrap().is_none());
    let limits = PageLimits {
        rows: 1,
        ..Default::default()
    };
    let changes = RangeQuery {
        selector: RangeSelector::EventChanges { start: 10, end: 21 },
        ..Default::default()
    };
    let page = client.range(&main, &changes, None, limits).unwrap();
    assert_eq!(page.items[0].version.id.transaction, 2);
    assert!(
        client
            .range(&draft, &changes, page.next.as_deref(), limits)
            .is_err()
    );
    let rest = client
        .range(&main, &changes, page.next.as_deref(), limits)
        .unwrap();
    assert_eq!(rest.items[0].version.id.transaction, 1);
    assert_eq!(rest.next, None);
    let history = client
        .history(&draft, "k", 0, PageLimits::default())
        .unwrap();
    assert_eq!(history.items[1].predecessor_origin.as_deref(), Some("main"));
    let feed = client.feed(&draft, 1, limits).unwrap();
    assert_eq!(feed.items[0].events, history.items[1..]);
    assert_eq!(
        client
            .audit(&draft, 0, PageLimits::default())
            .unwrap()
            .events,
        2
    );
    let all = SearchOptions {
        selector: SearchSelector::All,
        ..Default::default()
    };
    let hits = client.search(&main, "before", &all).unwrap();
    assert_eq!(hits.path, SearchPath::Index);
    assert_eq!(hits.items[0].version, history.items[0]);
    assert_eq!(
        client.search(&draft, "draft", &all).unwrap().path,
        SearchPath::Scan
    );
    let other = Running::start(false);
    assert!(client.reconnect(&other.path).is_err());
}

#[test]
fn a_waiting_subscriber_never_holds_up_the_publisher() {
    let server = Running::start(false);
    let mut consumer = server.client();
    let mut publisher = server.client();
    consumer.subscribe("sink", 0).unwrap();
    let worker = thread::spawn(move || consumer.poll("sink", PageLimits::default(), 5000).unwrap());
    let both = CommitRequest {
        request_id: "together".into(),
        mutations: vec![put("a", "1", 2), put("b", "2", 1)],
    };
    publisher.commit(&both).unwrap();
    let delivery = worker.join().unwrap();
    assert_eq!(delivery.items[0].events.len(), 2);
    let mut other = server.client();
    assert_eq!(
        other.poll("sink", PageLimits::default(), 0).unwrap(),
        delivery
    );
    let token = delivery.token.unwrap();
    assert_eq!(other.ack("sink", &token).unwrap().acknowledged, 1);
    assert_eq!(publisher.subscription("sink").unwrap().lag, 0);
}

#[test]
fn overlapping_clients_observe_one_decision_for_a_shared_claim() {
    let server = Running::start(false);
    let (ready, staged) = mpsc::channel();
    let mut release = Vec::new();
    let mut workers = Vec::new();
    for i in 0..5 {
        let mut client = server.client();
        let ready = ready.clone();
        let (permit, wait) = mpsc::channel();
        release.push(permit);
        workers.push(thread::spawn(move || {
            let mut tx = client.begin_transaction(&format!("claim/{i}")).unwrap();
            assert!(tx.point("seat", Selector::Latest).unwrap().is_none());
            tx.write(put("seat", &i.to_string(), 10)).unwrap();
            ready.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(10)).unwrap();
            tx.commit().unwrap()
        }));
    }
    for _ in &release {
        staged.recv_timeout(Duration::from_secs(8)).unwrap();
    }
    for permit in release {
        permit.send(()).unwrap();
    }
    let decisions: Vec<_> = workers.into_iter().map(|w| w.join().unwrap()).collect();
    assert_eq!(
        decisions
            .iter()
            .filter(|d| d.status == TransactionStatus::Committed)
            .count(),
        1
    );
    let mut client = server.client();
    for d in decisions {
        assert_eq!(client.outcome(&d.request_id).unwrap().as_ref(), Some(&d));
    }
    assert_eq!(client.info().unwrap().head, 1);
}

#[test]
fn rejected_local_step_drops_the_entire_staged_session() {
    let server = Running::start(false);
    let mut client = server.client();
    let mut tx = client.begin_transaction("too-large").unwrap();
    tx.write(put("a", "not alone", 1)).unwrap();
    let oversized = put("b", &"x".repeat(qoredb::service::MAX_REQUEST), 1);
    assert!(matches!(tx.write(oversized), Err(ClientError::Invalid(_))));
    assert!(tx.commit().is_err());
    let mut reconnected = client.reconnect(&server.path).unwrap();
    assert!(reconnected.outcome("too-large").unwrap().is_none());
    assert_eq!(reconnected.info().unwrap().head, 0);
}

#[test]
fn invalid_or_abandoned_sessions_never_publish_staged_writes() {
    let server = Running::start(false);
    let mut client = server.client();
    let mut tx = client.begin_transaction("bad").unwrap();
    tx.write(put("x", "invisible", 0)).unwrap();
    assert!(tx.point("x", Selector::Latest).is_err());
    assert!(tx.commit().is_err());
    {
        let mut tx = client.begin_transaction("unused").unwrap();
        tx.write(put("x", "also invisible", 0)).unwrap();
    }
    client
        .begin_transaction("explicit")
        .unwrap()
        .abort()
        .unwrap();
    assert_eq!(client.info().unwrap().head, 0);
    for name in ["bad", "unused", "explicit"] {
        assert!(client.outcome(name).unwrap().is_none());
    }
}
