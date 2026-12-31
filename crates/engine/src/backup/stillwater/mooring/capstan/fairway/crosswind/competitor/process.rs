use super::{plan, worker};
use std::io::{self, BufRead, BufReader};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const CHILD_TEST: &str =
    "backup::stillwater::mooring::capstan::fairway::crosswind::competitor::child_worker";
const MAX_LINE: usize = 512;

pub(super) type Receipt = (u64, Instant);

pub(super) enum Event {
    Ready,
    Done(io::Result<Vec<Receipt>>),
}

pub(super) struct Active {
    pub(super) child: Option<Child>,
    pub(super) stdin: Option<ChildStdin>,
    reader: Option<JoinHandle<()>>,
    pub(super) events: mpsc::Receiver<Event>,
}

impl Active {
    pub(super) fn kill_and_reap(&mut self) {
        drop(self.stdin.take());
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    pub(super) fn join_reader(&mut self) {
        if let Some(handle) = self.reader.take() {
            let _ = handle.join();
        }
    }

    pub(super) fn shutdown(&mut self) {
        self.kill_and_reap();
        self.join_reader();
    }

    pub(super) fn reap_until(
        &mut self,
        deadline: Instant,
    ) -> io::Result<(Option<ExitStatus>, bool)> {
        loop {
            let status = match self.child.as_mut() {
                Some(child) => child.try_wait()?,
                None => return Ok((None, false)),
            };
            if let Some(status) = status {
                self.child = None;
                return Ok((Some(status), false));
            }
            if Instant::now() >= deadline {
                self.kill_and_reap();
                return Ok((None, true));
            }
            thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn abandon(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

pub(super) fn spawn_worker(root: &std::path::Path, slots: usize) -> io::Result<Active> {
    let exe = std::env::current_exe()?;
    let mut child = Command::new(exe)
        .env(worker::ENV_ROOT, root)
        .env(worker::ENV_SLOTS, slots.to_string())
        .args([
            "--exact",
            CHILD_TEST,
            "--ignored",
            "--test-threads=1",
            "--nocapture",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let stdin = match child.stdin.take() {
        Some(stdin) => stdin,
        None => {
            abandon(child);
            return Err(io::Error::other("crosswind start pipe unavailable"));
        }
    };
    let stdout = match child.stdout.take() {
        Some(stdout) => stdout,
        None => {
            abandon(child);
            return Err(io::Error::other("crosswind receipt pipe unavailable"));
        }
    };
    let (tx, rx) = mpsc::channel();
    let reader = match thread::Builder::new()
        .name("crosswind-load-reader".into())
        .spawn(move || reader_loop(stdout, slots, tx))
    {
        Ok(reader) => reader,
        Err(error) => {
            abandon(child);
            return Err(error);
        }
    };
    let mut active = Active {
        child: Some(child),
        stdin: Some(stdin),
        reader: Some(reader),
        events: rx,
    };
    match active.events.recv_timeout(plan::READY_TIMEOUT) {
        Ok(Event::Ready) => {}
        Ok(Event::Done(Err(error))) => return Err(error),
        Ok(Event::Done(Ok(_))) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "crosswind load worker finished before ready",
            ));
        }
        Err(RecvTimeoutError::Timeout) => {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "crosswind load worker readiness timed out",
            ));
        }
        Err(RecvTimeoutError::Disconnected) => {
            active.shutdown();
            return Err(io::Error::other("crosswind load reader disconnected"));
        }
    }
    Ok(active)
}

fn reader_loop(stdout: ChildStdout, slots: usize, tx: Sender<Event>) {
    let result = collect(stdout, slots, &tx);
    let _ = tx.send(Event::Done(result));
}

fn collect(stdout: ChildStdout, slots: usize, tx: &Sender<Event>) -> io::Result<Vec<Receipt>> {
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "invalid crosswind load receipt");
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    let mut ready = false;
    let mut last = None;
    let mut receipts = Vec::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            break;
        }
        if n > MAX_LINE {
            return Err(bad());
        }
        let text = line.trim_end_matches(['\n', '\r']);
        if let Some(at) = text.find(plan::READY_TOKEN) {
            if !text[at + plan::READY_TOKEN.len()..].is_empty() || ready {
                return Err(bad());
            }
            ready = true;
            if tx.send(Event::Ready).is_err() {
                return Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "crosswind ready channel closed",
                ));
            }
            continue;
        }
        if let Some(at) = text.find(plan::RECEIPT_TOKEN) {
            if !ready {
                return Err(bad());
            }
            let rest = &text[at + plan::RECEIPT_TOKEN.len()..];
            let slot = plan::parse_receipt(rest, slots, last)?;
            last = Some(slot);
            receipts.push((slot, Instant::now()));
        }
    }
    if !ready {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "crosswind load worker exited before ready",
        ));
    }
    Ok(receipts)
}
