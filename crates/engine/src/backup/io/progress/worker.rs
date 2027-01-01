//! Test-only ordered syncs. The copying thread owns the only completion credit.
mod tests;

use super::{ACTIVE, MAX_MARKS};
use std::{
    fs::File,
    io,
    sync::mpsc::{self, Receiver, SyncSender},
    thread::{self, JoinHandle},
    time::Instant,
};

pub(super) fn enable() {
    ACTIVE.with(|cell| {
        let mut probe = cell.borrow_mut();
        let p = probe.as_mut().expect("active receiver");
        assert!(p.step_bytes.is_some() && p.writes.is_empty());
        p.overlap = true;
    });
}

struct Completion {
    start: Instant,
    end: Instant,
    result: io::Result<()>,
}

struct Worker {
    submit: Option<SyncSender<bool>>,
    completed: Receiver<Completion>,
    task: Option<JoinHandle<()>>,
    pending: Option<u64>,
    step: u64,
}

fn disconnected() -> io::Error {
    io::Error::other("receiver sync worker did not complete")
}

impl Worker {
    fn launch(
        step: u64,
        mut sync: impl FnMut() -> io::Result<()> + Send + 'static,
    ) -> io::Result<Self> {
        let (submit, work) = mpsc::sync_channel(1);
        let (send, completed) = mpsc::sync_channel(1);
        let task = thread::Builder::new()
            .name("qoredb-receiver-sync".into())
            .spawn(move || {
                for fail in work {
                    let start = Instant::now();
                    let mut result = sync();
                    let end = Instant::now();
                    if fail && result.is_ok() {
                        result = Err(io::Error::other("injected worker sync failure"));
                    }
                    let failed = result.is_err();
                    if send.send(Completion { start, end, result }).is_err() || failed {
                        break;
                    }
                }
            })?;
        Ok(Self {
            submit: Some(submit),
            completed,
            task: Some(task),
            pending: None,
            step,
        })
    }

    fn collect(&mut self) -> io::Result<()> {
        let Some(boundary) = self.pending.take() else {
            return Ok(());
        };
        let start = Instant::now();
        let done = self.completed.recv().map_err(|_| disconnected())?;
        let end = Instant::now();
        ACTIVE.with(|cell| {
            let mut probe = cell.borrow_mut();
            let p = probe.as_mut().unwrap();
            assert!(p.steps.len() < MAX_MARKS);
            p.steps.push((boundary, done.start, done.end));
            p.waits.push((boundary, start, end));
            if done.result.is_ok() {
                p.synced = boundary;
            }
        });
        done.result
    }

    fn submit_at(&mut self, total: u64) -> io::Result<()> {
        if !total.is_multiple_of(self.step) {
            return Ok(());
        }
        self.collect()?;
        let fail = ACTIVE.with(|cell| {
            let mut probe = cell.borrow_mut();
            let p = probe.as_mut().unwrap();
            assert_eq!(p.synced + self.step, total);
            std::mem::take(&mut p.fail_next)
        });
        self.submit
            .as_ref()
            .ok_or_else(disconnected)?
            .send(fail)
            .map_err(|_| disconnected())?;
        self.pending = Some(total);
        Ok(())
    }

    fn join(&mut self) -> io::Result<()> {
        drop(self.submit.take());
        if let Some(task) = self.task.take() {
            task.join().map_err(|_| disconnected())?;
        }
        Ok(())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // At most one result fits in the one-place return channel. Even an
        // early copy error cannot abandon a worker holding the staging file.
        let _ = self.join();
    }
}

pub(in super::super) struct Syncer(Option<Worker>);

impl Syncer {
    pub(in super::super) fn start(sink: Option<&File>) -> io::Result<Self> {
        let step = ACTIVE.with(|cell| {
            cell.borrow()
                .as_ref()
                .filter(|p| p.overlap)
                .and_then(|p| p.step_bytes)
        });
        let Some((file, step)) = sink.zip(step) else {
            return Ok(Self(None));
        };
        let writer = file.try_clone()?;
        Ok(Self(Some(Worker::launch(step, move || {
            writer.sync_data()
        })?)))
    }

    pub(in super::super) fn due(&mut self, total: u64, output: &mut File) -> io::Result<()> {
        match &mut self.0 {
            None => super::sync_due(total, output),
            Some(worker) => worker.submit_at(total),
        }
    }

    pub(in super::super) fn finish(mut self) -> io::Result<()> {
        if let Some(mut worker) = self.0.take() {
            let result = worker.collect();
            let joined = worker.join();
            result?;
            joined?;
        }
        Ok(())
    }
}
