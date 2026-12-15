//! Black-box checks for bounded online index maintenance through the local service.

#[path = "online_index/automatic.rs"]
mod automatic;
#[path = "online_index/backlog.rs"]
mod backlog;
#[path = "online_index/controls.rs"]
mod controls;

use qoredb::service::{
    Client, MaintenanceMode, MaintenanceOptions, MaintenanceStatus, Server, ServerOptions,
};
use qoredb::{
    BranchCut, BranchSearchPage, CommitRequest, Mutation, Operation, SearchOptions, SearchPath,
    SearchSelector, Selector, Store, StoreOptions,
};
use std::fs::{self, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

const MAX_BATCH_BYTES: usize = 8 * 1024 * 1024;
const WAIT: Duration = Duration::from_secs(20);

struct Running {
    socket: PathBuf,
    thread: Option<thread::JoinHandle<io::Result<()>>>,
}

impl Running {
    fn managed(
        root: &Path,
        socket: &Path,
        mode: MaintenanceMode,
        rows: usize,
        interval_ms: u64,
        group_size: usize,
    ) -> Self {
        let store = Store::open(root, StoreOptions::default()).unwrap();
        let options = MaintenanceOptions {
            mode,
            rows,
            interval_ms,
        };
        let server =
            Server::bind_managed(store, socket, ServerOptions::default(), group_size, options)
                .unwrap();
        Self::spawn(server, socket)
    }

    fn legacy(root: &Path, socket: &Path, grouped: bool) -> Self {
        let store = Store::open(root, StoreOptions::default()).unwrap();
        let server = if grouped {
            Server::bind_grouped(store, socket, ServerOptions::default(), 4).unwrap()
        } else {
            Server::bind(store, socket, ServerOptions::default()).unwrap()
        };
        Self::spawn(server, socket)
    }

    fn spawn(server: Server, socket: &Path) -> Self {
        let socket = socket.to_path_buf();
        let thread = thread::spawn(move || server.run());
        Self {
            socket,
            thread: Some(thread),
        }
    }

    fn client(&self) -> Client {
        Client::connect_with_timeout(&self.socket, Duration::from_secs(10)).unwrap()
    }

    fn stop(&mut self) {
        let Some(handle) = self.thread.take() else {
            return;
        };
        let closed = Client::connect_with_timeout(&self.socket, Duration::from_secs(3))
            .and_then(|mut c| c.shutdown());
        if !thread::panicking() {
            closed.expect("shutdown request failed");
            handle
                .join()
                .expect("server thread panicked")
                .expect("server run failed");
            assert!(!self.socket.exists(), "server left its socket behind");
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
    }
}

fn temp() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), Permissions::from_mode(0o700)).unwrap();
    dir
}

fn put(entity: &str, payload: &str, time: i64) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(time),
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

fn delete(entity: &str, time: i64) -> Mutation {
    Mutation {
        operation: Operation::Delete {
            reason: "gone".into(),
        },
        ..put(entity, "", time)
    }
}

fn request(id: String, mutation: Mutation) -> CommitRequest {
    CommitRequest {
        request_id: id,
        mutations: vec![mutation],
    }
}

/// Seeds one live document per commit. `targets` carry an uncommon term so a
/// query over them stays selective; the remaining documents keep the corpus dense.
fn seed(root: &Path, count: usize, targets: &[usize]) {
    let mut store = Store::create(root, StoreOptions::default()).unwrap();
    for i in 0..count {
        let payload = if targets.contains(&i) {
            "target red apple"
        } else {
            "filler text only"
        };
        let mutation = put(&format!("doc/{i}"), payload, i as i64);
        store
            .commit(&request(format!("seed/{i}"), mutation))
            .unwrap();
    }
}

/// Sixteen commits leave four live documents, two of which match `target`.
fn seed_four_documents(root: &Path) {
    let mut store = Store::create(root, StoreOptions::default()).unwrap();
    let mut events = vec![
        put("a", "target a", 1),
        put("b", "target b", 2),
        put("c", "filler c", 3),
        put("d", "filler d", 4),
    ];
    for i in 0..6 {
        let entity = format!("gone/{i}");
        events.push(put(&entity, "filler gone", 10 + 2 * i));
        events.push(delete(&entity, 11 + 2 * i));
    }
    for (i, mutation) in events.into_iter().enumerate() {
        events_commit(&mut store, i, mutation);
    }
}

fn events_commit(store: &mut Store, i: usize, mutation: Mutation) {
    store
        .commit(&request(format!("event/{i}"), mutation))
        .unwrap();
}

/// Nine commits leave only three live payload documents at the head.
fn seed_thin(root: &Path) {
    let mut store = Store::create(root, StoreOptions::default()).unwrap();
    let events = [
        put("a", "target a", 1),
        put("b", "target b", 2),
        put("c", "target c", 3),
        put("d", "gone target", 4),
        delete("d", 5),
        put("e", "gone target", 6),
        delete("e", 7),
        put("f", "gone target", 8),
        delete("f", 9),
    ];
    for (i, mutation) in events.into_iter().enumerate() {
        store
            .commit(&request(format!("thin/{i}"), mutation))
            .unwrap();
    }
}

fn empty(root: &Path) {
    Store::create(root, StoreOptions::default()).unwrap();
}

fn wait_for(
    client: &mut Client,
    timeout: Duration,
    mut done: impl FnMut(&MaintenanceStatus) -> bool,
) -> MaintenanceStatus {
    let deadline = Instant::now() + timeout;
    loop {
        let status = client.maintenance().unwrap();
        if done(&status) {
            return status;
        }
        if Instant::now() >= deadline {
            panic!(
                "maintenance condition not met: head={} text={:?} text_pending={} time={:?} time_pending={}",
                status.head, status.text, status.text_pending, status.time, status.time_pending
            );
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn wait_complete(client: &mut Client, head: u64) -> MaintenanceStatus {
    wait_for(client, WAIT, |status| {
        status.head == head
            && status
                .text
                .is_some_and(|text| text.complete && text.through == head)
    })
}

fn assert_no_index(status: &MaintenanceStatus) {
    assert!(status.text.is_none());
    assert!(!status.text_pending);
    assert_eq!(status.text_batches, 0);
}

fn assert_batch_bounds(status: &MaintenanceStatus, rows: usize) {
    assert!(status.max_batch_transactions <= rows);
    assert!(status.max_batch_bytes <= MAX_BATCH_BYTES);
    if status.text_transactions > 0 {
        assert!(status.text_batches > 0);
        assert!(status.text_transactions >= status.text_batches);
        assert!(status.max_batch_transactions > 0);
        assert!(status.max_batch_bytes > 0);
        assert!(status.decoded_bytes > 0);
    }
    if status.time_transactions > 0 {
        assert!(status.time_batches > 0);
        assert!(status.time_transactions >= status.time_batches);
        assert!(status.max_batch_transactions > 0);
        assert!(status.max_batch_bytes > 0);
    }
}

fn first_page(client: &mut Client, cut: &BranchCut) -> BranchSearchPage {
    client
        .search(
            cut,
            "target",
            &SearchOptions {
                selector: SearchSelector::One(Selector::Latest),
                rows: 1,
                ..Default::default()
            },
        )
        .unwrap()
}

/// The indexed and authority-scan answers must agree page by page. The index
/// must also touch no more decoded bytes or examined versions than the scan.
fn assert_same_answer(client: &mut Client, cut: &BranchCut, text: &str, selector: SearchSelector) {
    let mut cursor = None;
    let mut pages = 0;
    loop {
        let base = SearchOptions {
            selector,
            rows: 1,
            after: cursor.clone(),
            ..Default::default()
        };
        let indexed = client.search(cut, text, &base).unwrap();
        let scanned = client
            .search(
                cut,
                text,
                &SearchOptions {
                    scan: true,
                    ..base.clone()
                },
            )
            .unwrap();
        assert_eq!(indexed.path, SearchPath::Index);
        assert_eq!(scanned.path, SearchPath::Scan);
        assert_eq!(&indexed.cut, cut);
        assert_eq!(indexed.branch, scanned.branch);
        assert_eq!(indexed.selector, scanned.selector);
        assert_eq!(indexed.terms, scanned.terms);
        assert_eq!(indexed.documents, scanned.documents);
        assert_eq!(indexed.tokens, scanned.tokens);
        assert_eq!(indexed.total_hits, scanned.total_hits);
        assert_eq!(indexed.items, scanned.items);
        assert_eq!(indexed.next, scanned.next);
        assert!(indexed.examined <= scanned.examined);
        assert!(indexed.decoded_bytes <= scanned.decoded_bytes);
        cursor = scanned.next;
        pages += 1;
        assert!(pages <= 64, "search did not terminate");
        if cursor.is_none() {
            break;
        }
    }
    assert!(pages >= 2, "expected a continuation page");
}

fn invalid_bind(rows: usize, interval_ms: u64) -> io::Error {
    let dir = temp();
    let root = dir.path().join("data");
    let store = Store::create(&root, StoreOptions::default()).unwrap();
    let socket = dir.path().join("bad.sock");
    match Server::bind_managed(
        store,
        &socket,
        ServerOptions::default(),
        1,
        MaintenanceOptions {
            mode: MaintenanceMode::Eager,
            rows,
            interval_ms,
        },
    ) {
        Ok(_) => panic!("accepted rows={rows} interval_ms={interval_ms}"),
        Err(error) => error,
    }
}
