use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use redb::{ReadableDatabase, ReadableTable};

use crate::schema::{ENTITIES, FRAMES, HISTORY, REQUESTS, TIME};
use crate::{CommitRequest, Mutation, Operation, Store, StoreInfo, StoreOptions};

use super::super::{CrashPoint, arm};

const CHILD_ENV: &str = "QOREDB_SERIES_CRASH_CHILD";
const ROOT_ENV: &str = "QOREDB_SERIES_CRASH_ROOT";
const SCENARIO_ENV: &str = "QOREDB_SERIES_CRASH_SCENARIO";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Scenario {
    Grouped,
    AfterGroup,
    Joining,
    AfterJoin,
    Scalar,
}

pub(super) fn options() -> StoreOptions {
    StoreOptions::default()
}

pub(super) fn put(entity: &str, time: Option<i64>, payload: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: time,
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

pub(super) fn delete(entity: &str, time: Option<i64>, reason: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: time,
        operation: Operation::Delete {
            reason: reason.into(),
        },
    }
}

pub(super) fn restore(entity: &str, time: Option<i64>, payload: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: time,
        operation: Operation::Restore {
            payload: payload.into(),
        },
    }
}

pub(super) fn request(id: &str, mutations: Vec<Mutation>) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations,
    }
}

pub(super) fn base_request() -> CommitRequest {
    request("base", vec![put("base", Some(1), "base-v1")])
}

/// Four positions covering repeated keys, an effective-time tie, a delete and
/// a restore. Positions 3 and 4 depend on the earlier positions.
pub(super) fn series_requests() -> Vec<CommitRequest> {
    vec![
        request(
            "series-1",
            vec![put("alpha", Some(10), "a1"), put("tie", Some(7), "t1")],
        ),
        request(
            "series-2",
            vec![put("alpha", Some(20), "a2"), put("tie", Some(7), "t2")],
        ),
        request(
            "series-3",
            vec![
                delete("alpha", Some(30), "gone"),
                put("beta", Some(5), "b1"),
            ],
        ),
        request(
            "series-4",
            vec![
                restore("alpha", Some(40), "a3"),
                delete("beta", Some(6), "gone"),
            ],
        ),
    ]
}

pub(super) fn child_context() -> Option<(Scenario, PathBuf)> {
    std::env::var_os(CHILD_ENV)?;
    let root = PathBuf::from(std::env::var_os(ROOT_ENV).expect("child root env"));
    let scenario = match &*std::env::var(SCENARIO_ENV).expect("child scenario env") {
        "grouped" => Scenario::Grouped,
        "after-group" => Scenario::AfterGroup,
        "joining" => Scenario::Joining,
        "after-join" => Scenario::AfterJoin,
        "scalar" => Scenario::Scalar,
        other => panic!("unrecognized child scenario {other}"),
    };
    Some((scenario, root))
}

/// Runs inside the spawned libtest child: open the seeded store, arm the real
/// hook and publish. The hook aborts the process at the armed point.
pub(super) fn run_child(scenario: Scenario, root: &Path) -> ! {
    let mut store = Store::open(root, options()).expect("open seeded store");
    let base = store.pin(None).expect("pin seeded head");
    arm(match scenario {
        Scenario::Grouped | Scenario::Joining => CrashPoint::BeforeGroupCommit,
        Scenario::AfterGroup | Scenario::AfterJoin => CrashPoint::BeforeGroupAck,
        Scenario::Scalar => CrashPoint::AfterScalarCommit(1),
    });
    if matches!(scenario, Scenario::Joining | Scenario::AfterJoin) {
        let mut batch = series_requests();
        let followers = batch.split_off(1);
        store
            .publish_group(&mut batch, followers.into_iter())
            .unwrap();
        panic!("joined group missed crash point");
    }
    match store.publish_series(
        base,
        &series_requests(),
        scenario != Scenario::Scalar,
        |_| Ok(()),
    ) {
        Ok(_) => panic!("series crash point did not abort the child"),
        Err(error) => panic!("series failed before the crash point: {error}"),
    }
}

pub(super) fn spawn(test: &str, root: &Path, scenario: Scenario) -> (ExitStatus, String) {
    let scenario = match scenario {
        Scenario::Grouped => "grouped",
        Scenario::AfterGroup => "after-group",
        Scenario::Joining => "joining",
        Scenario::AfterJoin => "after-join",
        Scenario::Scalar => "scalar",
    };
    let output = Command::new(std::env::current_exe().expect("test executable"))
        .arg("--exact")
        .arg(test)
        .arg("--nocapture")
        .env(CHILD_ENV, "1")
        .env(ROOT_ENV, root)
        .env(SCENARIO_ENV, scenario)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn libtest crash child");
    let mut log = String::from_utf8_lossy(&output.stdout).into_owned();
    log.push_str(&String::from_utf8_lossy(&output.stderr));
    (output.status, log)
}

pub(super) fn assert_aborted(status: ExitStatus, log: &str) {
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(
        status.signal(),
        Some(6),
        "child must die by SIGABRT, status={status:?}, output:\n{log}"
    );
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Tables {
    frames: Vec<(u64, Vec<u8>)>,
    requests: Vec<(String, u64, [u8; 32], u16)>,
    entities: Vec<(String, crate::schema::EntityRow)>,
    history: Vec<((String, u64), u16)>,
    time: Vec<((String, i64, u64), u16)>,
    info: StoreInfo,
}

/// Reads every authority table so a series store can be compared with the same
/// base published by scalar commits. The stores must share a store ID.
pub(super) fn tables(store: &Store) -> Tables {
    let tx = store.db.begin_read().expect("read tables");
    let mut frames = vec![];
    for row in tx.open_table(FRAMES).unwrap().iter().unwrap() {
        let (key, value) = row.unwrap();
        frames.push((key.value(), value.value().to_vec()));
    }
    let mut requests = vec![];
    for row in tx.open_table(REQUESTS).unwrap().iter().unwrap() {
        let (key, value) = row.unwrap();
        requests.push((
            key.value().to_owned(),
            value.value().0,
            value.value().1,
            value.value().2,
        ));
    }
    let mut entities = vec![];
    for row in tx.open_table(ENTITIES).unwrap().iter().unwrap() {
        let (key, value) = row.unwrap();
        entities.push((key.value().to_owned(), value.value()));
    }
    let mut history = vec![];
    for row in tx.open_table(HISTORY).unwrap().iter().unwrap() {
        let (key, value) = row.unwrap();
        history.push(((key.value().0.to_owned(), key.value().1), value.value()));
    }
    let mut time = vec![];
    for row in tx.open_table(TIME).unwrap().iter().unwrap() {
        let (key, value) = row.unwrap();
        time.push((
            (key.value().0.to_owned(), key.value().1, key.value().2),
            value.value(),
        ));
    }
    drop(tx);
    Tables {
        frames,
        requests,
        entities,
        history,
        time,
        info: store.info().expect("store info"),
    }
}

/// Copies a seeded store file so the reference and series handles share the
/// exact store ID and base state.
pub(super) fn seeded_pair(tmp: &tempfile::TempDir) -> (PathBuf, PathBuf) {
    let series = tmp.path().join("series");
    let scalar = tmp.path().join("scalar");
    {
        let mut store = Store::create(&series, options()).expect("create seeded store");
        store
            .commit(&base_request())
            .expect("seed base transaction");
    }
    std::fs::create_dir(&scalar).expect("create reference directory");
    std::fs::copy(
        series.join(crate::STORE_FILE),
        scalar.join(crate::STORE_FILE),
    )
    .expect("copy seeded authority");
    (series, scalar)
}

pub(super) fn create(root: &Path) -> Store {
    Store::create(root, options()).expect("create store")
}

pub(super) fn open(root: &Path) -> Store {
    Store::open(root, options()).expect("open store")
}
