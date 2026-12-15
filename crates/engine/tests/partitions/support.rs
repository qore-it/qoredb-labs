//! Shared server, workload and independent-answer helpers for partition tests.

pub(crate) use qoredb::service::{
    Client, ClientError, MaintenanceMode, MaintenanceOptions, MaintenanceStatus, PartitionOptions,
    PartitionStatus, Server, ServerOptions,
};
pub(crate) use qoredb::{
    BranchCut, BranchVersion, CommitRequest, Condition, Mutation, Operation, PageLimits,
    PartitionInfo, RangeQuery, RangeSelector, Receipt, SearchOptions, SearchPath, SearchSelector,
    Selector, Store, StoreOptions, TransactionRequest, TransactionStatus, VersionId,
};
pub(crate) use std::fs::{self, Permissions};
pub(crate) use std::io;
pub(crate) use std::os::unix::fs::PermissionsExt;
pub(crate) use std::path::{Path, PathBuf};
pub(crate) use std::thread::{self, JoinHandle};
pub(crate) use std::time::{Duration, Instant};

pub(crate) const ENTITIES: usize = 10;
pub(crate) const WAIT: Duration = Duration::from_secs(20);
pub(crate) const MAX_BATCH_BYTES: usize = 8 * 1024 * 1024;

pub(crate) fn temp() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), Permissions::from_mode(0o700)).unwrap();
    dir
}

pub(crate) struct Running {
    socket: PathBuf,
    thread: Option<JoinHandle<io::Result<()>>>,
}

#[derive(Clone, Copy)]
pub(crate) enum Legacy {
    Bind,
    Grouped,
    Managed(MaintenanceOptions),
}

impl Running {
    pub(crate) fn partitioned(
        socket: &Path,
        root: &Path,
        group_size: usize,
        maintenance: MaintenanceOptions,
        partition: PartitionOptions,
    ) -> Self {
        let store = Store::open(root, StoreOptions::default()).unwrap();
        Self::spawn(
            Server::bind_partitioned(
                store,
                socket,
                ServerOptions::default(),
                group_size,
                maintenance,
                partition,
            )
            .unwrap(),
            socket,
        )
    }

    pub(crate) fn created_partitioned(
        socket: &Path,
        root: &Path,
        group_size: usize,
        maintenance: MaintenanceOptions,
        partition: PartitionOptions,
    ) -> Self {
        let store = Store::create(root, StoreOptions::default()).unwrap();
        Self::spawn(
            Server::bind_partitioned(
                store,
                socket,
                ServerOptions::default(),
                group_size,
                maintenance,
                partition,
            )
            .unwrap(),
            socket,
        )
    }

    pub(crate) fn legacy(socket: &Path, root: &Path, kind: Legacy) -> Self {
        let store = Store::open(root, StoreOptions::default()).unwrap();
        let server = match kind {
            Legacy::Bind => Server::bind(store, socket, ServerOptions::default()).unwrap(),
            Legacy::Grouped => {
                Server::bind_grouped(store, socket, ServerOptions::default(), 4).unwrap()
            }
            Legacy::Managed(options) => {
                Server::bind_managed(store, socket, ServerOptions::default(), 4, options).unwrap()
            }
        };
        Self::spawn(server, socket)
    }

    pub(crate) fn spawn(server: Server, socket: &Path) -> Self {
        let socket = socket.to_path_buf();
        let thread = thread::spawn(move || server.run());
        Self {
            socket,
            thread: Some(thread),
        }
    }

    pub(crate) fn client(&self) -> Client {
        Client::connect_with_timeout(&self.socket, Duration::from_secs(10)).unwrap()
    }

    pub(crate) fn socket(&self) -> &Path {
        &self.socket
    }

    pub(crate) fn stop(&mut self) {
        let Some(handle) = self.thread.take() else {
            return;
        };
        let closed = Client::connect_with_timeout(&self.socket, Duration::from_secs(3))
            .and_then(|mut client| client.shutdown());
        if closed.is_ok() {
            let result = handle.join();
            if thread::panicking() {
                return;
            }
            result
                .expect("server thread panicked")
                .expect("server run failed");
            assert!(!self.socket.exists(), "server left its socket behind");
        } else if !thread::panicking() {
            panic!("shutdown request failed: {closed:?}");
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
    }
}

pub(crate) fn put(entity: &str, payload: &str, time: i64) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(time),
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

pub(crate) fn request(id: &str, mutation: Mutation) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: vec![mutation],
    }
}

pub(crate) fn entity(i: usize) -> String {
    format!("doc/{}", i % ENTITIES)
}

pub(crate) fn payload(i: usize) -> String {
    if matches!(i % ENTITIES, 3 | 7) {
        format!("target amber v{i}")
    } else if i.is_multiple_of(11) {
        format!("target filler v{i}")
    } else {
        format!("quartz filler v{i}")
    }
}

pub(crate) fn mutation(i: usize) -> Mutation {
    put(&entity(i), &payload(i), i as i64)
}

/// Commit one transaction of the shared workload and return its receipt.
pub(crate) fn commit(client: &mut Client, i: usize) -> Receipt {
    let receipt = client
        .commit(&request(&format!("w{i}"), mutation(i)))
        .unwrap();
    assert_eq!(receipt.sequence, i as u64 + 1);
    receipt
}

pub(crate) fn seed(root: &Path, count: usize) {
    let mut store = Store::create(root, StoreOptions::default()).unwrap();
    for i in 0..count {
        let receipt = store
            .commit(&request(&format!("w{i}"), mutation(i)))
            .unwrap();
        assert_eq!(receipt.sequence, i as u64 + 1);
    }
}

pub(crate) fn latest_index(n: usize, entity: usize) -> Option<usize> {
    (0..n).rev().find(|i| i % ENTITIES == entity)
}

/// Latest transaction for one entity at a cut of `n` recorded positions.
pub(crate) fn latest(n: usize, entity: usize) -> Option<(u64, String)> {
    latest_index(n, entity).map(|i| (i as u64 + 1, payload(i)))
}

pub(crate) fn assert_latest(client: &mut Client, cut: &BranchCut, n: usize) {
    for e in 0..ENTITIES {
        let key = entity(e);
        match latest(n, e) {
            Some((transaction, text)) => {
                let version = client
                    .point(cut, &key, Selector::Latest)
                    .unwrap()
                    .unwrap_or_else(|| panic!("missing {key} at {n}"));
                assert_eq!(
                    version.version.id,
                    VersionId {
                        transaction,
                        ordinal: 0
                    }
                );
                assert_eq!(
                    version.version.operation.payload(),
                    Some(text.as_str()),
                    "{key} at {n}"
                );
            }
            None => {
                assert!(
                    client.point(cut, &key, Selector::Latest).unwrap().is_none(),
                    "{key} exists before its first write"
                );
            }
        }
    }
}

pub(crate) fn point(
    client: &mut Client,
    cut: &BranchCut,
    key: &str,
    selector: Selector,
) -> Option<BranchVersion> {
    client.point(cut, key, selector).unwrap()
}

/// Independent expected hit set for the shared workload at `n` positions.
pub(crate) fn expected_hits(n: usize, text: &str, selector: SearchSelector) -> Vec<(u64, String)> {
    let mut hits = Vec::new();
    match selector {
        SearchSelector::One(Selector::Latest) => {
            for e in 0..ENTITIES {
                if let Some((transaction, body)) = latest(n, e)
                    && body.contains(text)
                {
                    hits.push((transaction, body));
                }
            }
        }
        SearchSelector::All => {
            for i in 0..n {
                let body = payload(i);
                if body.contains(text) {
                    hits.push((i as u64 + 1, body));
                }
            }
        }
        _ => panic!("unsupported search selector in the workload oracle"),
    }
    hits.sort();
    hits
}

/// Compare indexed and frame-scan answers page by page, then the independent answer.
pub(crate) fn assert_same_answer(
    client: &mut Client,
    cut: &BranchCut,
    text: &str,
    selector: SearchSelector,
    n: usize,
) {
    let mut cursor = None;
    let mut actual = Vec::new();
    let mut pages = 0;
    loop {
        let base = SearchOptions {
            selector,
            rows: 4,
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
        for hit in &indexed.items {
            actual.push((
                hit.version.version.id.transaction,
                hit.version.version.operation.payload().unwrap().to_owned(),
            ));
        }
        cursor = scanned.next;
        pages += 1;
        assert!(pages <= 64, "search did not terminate");
        if cursor.is_none() {
            break;
        }
    }
    actual.sort();
    assert_eq!(actual, expected_hits(n, text, selector));
}

pub(crate) fn wait_partitions(
    client: &mut Client,
    timeout: Duration,
    mut done: impl FnMut(&PartitionStatus) -> bool,
) -> PartitionStatus {
    let deadline = Instant::now() + timeout;
    loop {
        let status = client.partitions().unwrap();
        if done(&status) {
            return status;
        }
        if Instant::now() >= deadline {
            panic!(
                "partition condition not met: {:?} pending={} batches={} moved_transactions={} moved_bytes={}",
                status.info,
                status.pending,
                status.batches,
                status.moved_transactions,
                status.moved_bytes
            );
        }
        thread::sleep(Duration::from_millis(10));
    }
}

pub(crate) fn wait_settled(
    client: &mut Client,
    through: u64,
    timeout: Duration,
) -> PartitionStatus {
    wait_partitions(client, timeout, |status| {
        !status.pending && status.info.through == through
    })
}

pub(crate) fn wait_maintenance(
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
            panic!("maintenance condition not met: {status:?}");
        }
        thread::sleep(Duration::from_millis(10));
    }
}
