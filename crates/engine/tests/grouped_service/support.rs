//! Shared store, server and assertion helpers for the grouped-service tests.

pub(crate) use qoredb::service::{
    Client, ClientError, ClientResult, CommitStats, MAX_REQUEST, Server, ServerOptions,
};
pub(crate) use qoredb::{
    BranchCut, BranchTransaction, CommitRequest, Condition, MAX_VALUE_BYTES, Mutation, Operation,
    PageLimits, Receipt, SearchOptions, SearchPath, SearchSelector, Selector, Store, StoreOptions,
    TransactionRequest, TransactionStatus,
};
pub(crate) use std::collections::BTreeMap;
pub(crate) use std::fs::{self, Permissions};
pub(crate) use std::io;
pub(crate) use std::os::unix::fs::PermissionsExt;
pub(crate) use std::path::{Path, PathBuf};
pub(crate) use std::thread::{self, JoinHandle};
pub(crate) use std::time::Duration;

pub(crate) const WORDS: [&str; 12] = [
    "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "juliet",
    "kilo", "lima",
];

#[derive(Clone, Copy)]
pub(crate) enum Grouping {
    Direct,
    Bounded(usize),
}

pub(crate) struct Running {
    path: PathBuf,
    dir: Option<tempfile::TempDir>,
    thread: Option<JoinHandle<io::Result<()>>>,
}

pub(crate) fn permissive_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), Permissions::from_mode(0o700)).unwrap();
    dir
}

fn open_store(root: &Path) -> Store {
    Store::create(root.join("db"), StoreOptions::default()).unwrap()
}

pub(crate) fn indexed_store(root: &Path) -> Store {
    let mut store = open_store(root);
    store.index_text(None).unwrap();
    store
}

fn bind(store: Store, path: &Path, grouping: Grouping) -> Server {
    let options = ServerOptions::default();
    match grouping {
        Grouping::Direct => Server::bind(store, path, options).unwrap(),
        Grouping::Bounded(size) => Server::bind_grouped(store, path, options, size).unwrap(),
    }
}

impl Running {
    pub(crate) fn start(grouping: Grouping) -> Self {
        let dir = permissive_dir();
        let path = dir.path().join("db.sock");
        let server = bind(indexed_store(dir.path()), &path, grouping);
        Self {
            path,
            dir: Some(dir),
            thread: Some(thread::spawn(move || server.run())),
        }
    }

    /// Reopen the store left by [`Running::stop`] under a fresh server.
    pub(crate) fn resume(dir: tempfile::TempDir, grouping: Grouping) -> Self {
        let mut store = Store::open(dir.path().join("db"), StoreOptions::default()).unwrap();
        store.index_text(None).unwrap();
        let path = dir.path().join("db.sock");
        let server = bind(store, &path, grouping);
        Self {
            path,
            dir: Some(dir),
            thread: Some(thread::spawn(move || server.run())),
        }
    }

    pub(crate) fn client(&self) -> Client {
        Client::connect_with_timeout(&self.path, Duration::from_secs(8)).unwrap()
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn stop(&mut self) -> tempfile::TempDir {
        let handle = self.thread.take().unwrap();
        let mut client = self.client();
        client.shutdown().unwrap();
        handle.join().unwrap().unwrap();
        assert!(!self.path.exists());
        self.dir.take().unwrap()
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
            }
        }
    }
}

pub(crate) fn put(key: &str, value: &str, time: i64) -> Mutation {
    Mutation {
        entity: key.into(),
        event_time: Some(time),
        operation: Operation::Put {
            payload: value.into(),
        },
    }
}

pub(crate) fn request(id: &str, key: &str, value: &str, time: i64) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: vec![put(key, value, time)],
    }
}

pub(crate) fn feed(client: &mut Client, cut: &BranchCut) -> Vec<BranchTransaction> {
    let page = client.feed(cut, 0, PageLimits::default()).unwrap();
    assert_eq!(page.next, None);
    page.items
}

pub(crate) fn point_value(
    client: &mut Client,
    cut: &BranchCut,
    key: &str,
    selector: Selector,
) -> Option<String> {
    client
        .point(cut, key, selector)
        .unwrap()
        .map(|v| v.version.operation.payload().unwrap().to_owned())
}

pub(crate) fn conflict(result: &ClientResult<Receipt>) -> bool {
    matches!(result, Err(ClientError::Remote(e)) if e.code == "request_conflict")
}

pub(crate) fn assert_idle(stats: &CommitStats) {
    assert_eq!(stats.requests, 0, "requests");
    assert_eq!(stats.positions, 0, "positions");
    assert_eq!(stats.durable_commits, 0, "durable commits");
    assert_eq!(stats.shared_commits, 0, "shared commits");
    assert_eq!(stats.shared_positions, 0, "shared positions");
    assert_eq!(stats.replays, 0, "replays");
    assert_eq!(stats.rejected, 0, "rejected");
    assert_eq!(stats.failed, 0, "failed");
    assert_eq!(stats.isolated_batches, 0, "isolated batches");
    assert_eq!(stats.largest_group, 0, "largest group");
}

pub(crate) fn assert_consistent(stats: &CommitStats) {
    assert_eq!(
        stats.requests,
        stats.positions + stats.replays + stats.rejected + stats.failed
    );
    assert_eq!(
        stats.positions + stats.shared_commits,
        stats.durable_commits + stats.shared_positions
    );
    assert!(stats.shared_commits * 2 <= stats.shared_positions);
    assert!(stats.shared_positions <= stats.shared_commits * stats.largest_group as u64);
    assert!((1..=8).contains(&stats.group_size), "group bound");
    assert!(stats.largest_group <= stats.group_size, "group size cap");
    assert!(stats.positions <= stats.requests, "positions are requests");
    assert!(stats.durable_commits <= stats.requests, "durable commits");
    assert!(
        stats.shared_positions <= stats.positions,
        "shared positions"
    );
    assert!(stats.shared_commits <= stats.requests, "shared commits");
}
