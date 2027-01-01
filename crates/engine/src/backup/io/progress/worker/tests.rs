use super::super::{Chunks, completed, inject_next_sync_failure, observe_with};
use super::{Syncer, Worker, enable};
use crate::backup::{backup, io::stream, restore};
use crate::{CommitRequest, Error, Mutation, Operation, Store};
use std::{
    fs,
    io::{self, Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

const LIMIT: Duration = Duration::from_secs(10);

#[test]
fn a_later_write_can_finish_but_the_next_sync_cannot_overtake() {
    let (began, started) = mpsc::channel();
    let (let_finish, release) = mpsc::channel();
    let mut out = tempfile::tempfile().unwrap();
    let worker_file = out.try_clone().unwrap();
    let (_, trace) = observe_with(24, false, Some(8), || {
        enable();
        let mut calls = 0;
        let worker = Worker::launch(8, move || {
            calls += 1;
            if calls == 1 {
                began.send(()).unwrap();
                release.recv_timeout(LIMIT).unwrap();
            }
            worker_file.sync_data()
        })
        .unwrap();
        let mut pump = Syncer(Some(worker));
        out.write_all(&[1; 8]).unwrap();
        completed(8);
        pump.due(8, &mut out).unwrap();
        started.recv_timeout(LIMIT).unwrap();
        out.write_all(&[2; 8]).unwrap();
        completed(16);
        assert_eq!(pump.0.as_ref().unwrap().pending, Some(8));
        let_finish.send(()).unwrap();
        pump.due(16, &mut out).unwrap();
        assert_eq!(pump.0.as_ref().unwrap().pending, Some(16));
        out.write_all(&[3; 8]).unwrap();
        completed(24);
        pump.due(24, &mut out).unwrap();
        pump.finish().unwrap();
    });
    let steps = trace.steps();
    assert_eq!(steps.len(), 3);
    let second_write = trace.writes()[1].0;
    assert!(steps[0].1 <= second_write && second_write <= steps[0].2);
    for (i, &(pos, start, end)) in steps.iter().enumerate() {
        let (due, wait, returned) = trace.waits()[i];
        assert_eq!(pos, due);
        assert_eq!(trace.through(wait), (pos + 8).min(24));
        assert!(start <= end && end <= returned);
        if i > 0 {
            assert!(trace.waits()[i - 1].2 <= start);
        }
    }
}

#[test]
fn worker_only_receives_full_boundaries_even_with_short_reads() {
    for size in [1, 7, 8, 9, 15, 16, 17, 63, 64, 65] {
        let bytes = vec![7; size];
        let mut out = tempfile::tempfile().unwrap();
        let (result, trace) = observe_with(size as u64, false, Some(8), || {
            enable();
            stream(Chunks::new(&bytes, 3), size as u64, Some(&mut out))
        });
        assert_eq!(result.unwrap().0, size as u64);
        assert_eq!(trace.total(), size as u64);
        assert_eq!(trace.steps().len(), size / 8);
        assert_eq!(trace.waits().len(), size / 8);
        for (i, &(pos, _, end)) in trace.steps().iter().enumerate() {
            assert_eq!(pos, (i as u64 + 1) * 8);
            assert!(trace.through(end) <= pos + 8);
            assert_eq!(
                trace.through(trace.waits()[i].1),
                (pos + 8).min(size as u64)
            );
        }
    }
}

#[test]
fn a_failed_step_only_allows_one_buffer_of_lookahead() {
    let bytes = [9; 32];
    let mut input = Chunks::new(&bytes, 8);
    let mut out = tempfile::tempfile().unwrap();
    let (result, trace) = observe_with(32, false, Some(8), || {
        enable();
        inject_next_sync_failure();
        stream(&mut input, 32, Some(&mut out))
    });
    assert!(matches!(result, Err(Error::Io(_))));
    assert_eq!(input.pos, 16);
    assert_eq!(trace.steps().len(), 1);
    assert_eq!(trace.total(), 16);
}

#[test]
fn io_errors_and_disconnection_cannot_look_like_completion() {
    let mut sink = fs::OpenOptions::new()
        .write(true)
        .open("/dev/null")
        .unwrap();
    let (result, trace) = observe_with(8, false, Some(8), || {
        enable();
        stream([1u8; 8].as_slice(), 8, Some(&mut sink))
    });
    assert!(matches!(result, Err(Error::Io(_))));
    assert_eq!(trace.steps().len(), 1);
    let mut file = tempfile::tempfile().unwrap();
    let (result, _) = observe_with(8, false, Some(8), || {
        enable();
        let worker = Worker::launch(8, || panic!("test worker failure")).unwrap();
        let mut pump = Syncer(Some(worker));
        pump.due(8, &mut file)?;
        pump.finish()
    });
    assert!(result.is_err());
}

#[test]
fn copy_error_joins_worker_before_cleaning_up() {
    struct Interrupted;
    impl Read for Interrupted {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("synthetic read failure"))
        }
    }
    let mut out = tempfile::tempfile().unwrap();
    let (result, trace) = observe_with(16, false, Some(8), || {
        enable();
        stream([0u8; 8].as_slice().chain(Interrupted), 16, Some(&mut out))
    });
    assert!(matches!(result, Err(Error::Io(_))));
    assert_eq!(trace.total(), 8);
    let signal = Arc::new(AtomicBool::new(false));
    let done = signal.clone();
    let (_, _) = observe_with(8, false, Some(8), || {
        enable();
        let worker = Worker::launch(8, move || {
            done.store(true, Ordering::Release);
            Ok(())
        })
        .unwrap();
        let mut pump = Syncer(Some(worker));
        pump.due(8, &mut out).unwrap();
        drop(pump);
        assert!(signal.load(Ordering::Acquire));
    });
}

#[test]
fn a_failed_eof_drain_never_publishes_or_proceeds_to_final_sync() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("writer");
    let package = temp.path().join("verified");
    let dest = temp.path().join("receiver");
    let mut db = Store::create(&source, Default::default()).unwrap();
    db.commit(&CommitRequest {
        request_id: "seed".into(),
        mutations: vec![Mutation {
            entity: "k".into(),
            event_time: None,
            operation: Operation::Put {
                payload: "v".into(),
            },
        }],
    })
    .unwrap();
    drop(db);
    let report = backup(&source, &package, Default::default()).unwrap();
    let size = report.physical_bytes;
    let (failed, trace) = observe_with(size, false, Some(size), || {
        enable();
        inject_next_sync_failure();
        restore(&package, &dest, Default::default())
    });
    assert!(matches!(failed, Err(Error::Io(_))));
    assert!(trace.1.is_empty());
    assert_eq!(trace.waits().len(), 1);
    assert!(!dest.exists());
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 2);
    let (ok, trace) = observe_with(size, false, Some(size / 2), || {
        enable();
        restore(&package, &dest, Default::default())
    });
    assert_eq!(ok.unwrap(), report);
    assert_eq!(trace.waits().len(), 2);
    assert!(trace.waits()[1].2 <= trace.receiver().unwrap()[0]);
    assert_eq!(
        fs::read(package.join(crate::STORE_FILE)).unwrap(),
        fs::read(dest.join(crate::STORE_FILE)).unwrap()
    );
}
