//! Direct test-harness transport for the held-out live handoff experiment.
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use qoredb_goals::GoalError;
use serde::Serialize;
use serde_json::{Value, json};

use super::super::exit::terminate;
use super::super::readiness::describe_failure;
use super::super::{DRAIN_LIMIT, READY_TIMEOUT, Service};
use crate::bench_server::protocol::{ReadyLine, StoreId, parse_ready};

const START_SCHEMA: &str = "qoredb-goals/handoff-start/v1";
const TRIAL_NAME: &str = "service::maintenance::handoff_lab::serve_trial";
const READY_MARKER: &[u8] = b"QOREDB_HANDOFF_READY ";

#[derive(Serialize)]
struct StartLine<'a> {
    schema: &'static str,
    store: &'a Path,
    socket: &'a Path,
    store_id: StoreId,
    refresh: bool,
}

fn expected_ready(socket: &str, pid: u32, id: StoreId, refresh: bool) -> Value {
    json!({
        "v": 1,
        "ready": true,
        "socket": socket,
        "pid": pid,
        "refresh": refresh,
        "store_id": id,
        "cache_bytes": 536_870_912u64,
        "max_clients": 16,
        "group_size": 8,
        "serial": false,
        "maintenance": {"mode": "auto", "rows": 16, "interval_ms": 1},
    })
}

fn parse_handoff_ready(
    payload: &str,
    socket: &str,
    pid: u32,
    id: StoreId,
    refresh: bool,
) -> Result<ReadyLine, GoalError> {
    let value: Value = serde_json::from_str(payload).map_err(|error| {
        GoalError::Invalid(format!("handoff readiness is not valid JSON: {error}"))
    })?;
    if value != expected_ready(socket, pid, id, refresh) {
        return Err(GoalError::Invalid(
            "handoff readiness JSON does not match the protocol".into(),
        ));
    }
    parse_ready(payload)
}

/// Bounded marker scan; after the marker line it drains stdout until EOF so
/// libtest's final summary cannot hit a closed pipe.
fn handoff_reader(stdout: impl Read + Send + 'static) -> Receiver<Result<String, GoalError>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::with_capacity(4096, stdout.take(DRAIN_LIMIT as u64 + 1));
        let mut line = Vec::new();
        let mut total = 0;
        loop {
            line.clear();
            match reader.read_until(b'\n', &mut line) {
                Ok(0) => break,
                Ok(n) => total += n,
                Err(error) => {
                    let _ = sender.send(Err(GoalError::Io(error)));
                    return;
                }
            }
            if total > DRAIN_LIMIT {
                let _ = sender.send(Err(GoalError::Invalid(format!(
                    "handoff readiness marker missing within {DRAIN_LIMIT} bytes"
                ))));
                return;
            }
            if let Some(payload) = line
                .strip_prefix(READY_MARKER)
                .and_then(|b| b.strip_suffix(b"\n"))
            {
                let result = String::from_utf8(payload.to_vec())
                    .map_err(|_| GoalError::Invalid("handoff readiness line is not UTF-8".into()));
                let _ = sender.send(result);
                let _ = std::io::copy(&mut reader.into_inner().into_inner(), &mut std::io::sink());
                return;
            }
        }
        let _ = sender.send(Err(GoalError::Invalid(
            "service closed stdout before handoff readiness".into(),
        )));
    });
    receiver
}

impl Service {
    pub fn start_handoff(
        binary: &Path,
        store: &Path,
        socket: &Path,
        id: StoreId,
        refresh: bool,
        log: &Path,
        deadline: Instant,
    ) -> Result<Self, GoalError> {
        let socket_text = socket
            .to_str()
            .ok_or_else(|| GoalError::Invalid("handoff socket path is not UTF-8".into()))?;
        let start = StartLine {
            schema: START_SCHEMA,
            store,
            socket,
            store_id: id,
            refresh,
        };
        let mut bytes = serde_json::to_vec(&start)?;
        bytes.push(b'\n');
        if bytes.len() > 4096 || Instant::now() >= deadline {
            return Err(GoalError::Invalid(
                "oversized or expired handoff start".into(),
            ));
        }
        let log_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(log)
            .map_err(|error| {
                GoalError::Invalid(format!("cannot create {}: {error}", log.display()))
            })?;
        let mut command = Command::new(binary);
        command
            .arg("--exact")
            .arg(TRIAL_NAME)
            .arg("--ignored")
            .arg("--nocapture")
            .arg("--test-threads=1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(log_file));
        let started = Instant::now();
        let mut child = command.spawn().map_err(|error| {
            GoalError::Invalid(format!(
                "cannot start {} handoff harness: {error}",
                binary.display()
            ))
        })?;
        let pid = child.id();
        let stdout = child.stdout.take().expect("piped");
        let receiver = handoff_reader(stdout);
        let mut stdin = child.stdin.take().expect("piped");
        let written = stdin.write_all(&bytes).and_then(|()| stdin.flush());
        drop(stdin);
        if let Err(error) = written {
            terminate(&mut child);
            return Err(describe_failure(
                binary,
                log,
                format!("cannot send the handoff start line: {error}"),
                &mut child,
            ));
        }
        let timeout = deadline
            .saturating_duration_since(Instant::now())
            .min(READY_TIMEOUT);
        let payload = match receiver.recv_timeout(timeout) {
            Ok(Ok(payload)) => payload,
            Ok(Err(error)) => {
                terminate(&mut child);
                return Err(describe_failure(binary, log, error.to_string(), &mut child));
            }
            Err(_) => {
                terminate(&mut child);
                return Err(describe_failure(
                    binary,
                    log,
                    format!("no handoff readiness marker within {} s", timeout.as_secs()),
                    &mut child,
                ));
            }
        };
        let ready = match parse_handoff_ready(&payload, socket_text, pid, id, refresh) {
            Ok(ready) => ready,
            Err(error) => {
                terminate(&mut child);
                return Err(describe_failure(binary, log, error.to_string(), &mut child));
            }
        };
        let meta = match socket.symlink_metadata() {
            Ok(meta) if meta.file_type().is_socket() && meta.mode() & 0o7777 == 0o600 => meta,
            _ => {
                terminate(&mut child);
                return Err(describe_failure(
                    binary,
                    log,
                    "wrong handoff endpoint or socket permissions".into(),
                    &mut child,
                ));
            }
        };
        Ok(Self {
            child,
            ready,
            identity: (meta.dev(), meta.ino()),
            readiness: started.elapsed(),
            socket: socket.to_path_buf(),
            exited: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench_server::protocol::Maintenance;
    use std::io::Cursor;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    fn receive(output: Vec<u8>) -> Result<String, GoalError> {
        handoff_reader(Cursor::new(output))
            .recv_timeout(Duration::from_secs(2))
            .expect("bounded readiness reader")
    }

    #[test]
    fn marker_is_found_around_libtest_chatter() {
        let mut output = vec![0xff, b'\n'];
        output
            .extend_from_slice(b"running 1 test\ntest chatter\n\nQOREDB_HANDOFF_READY {\"v\":1}\n");
        output.extend_from_slice(b"test result: ok. 1 passed; 0 failed\n");
        assert_eq!(receive(output).expect("marker payload"), "{\"v\":1}");
    }

    #[test]
    fn marker_inside_chatter_is_not_readiness() {
        let output = b"starting QOREDB_HANDOFF_READY {\"v\":1}\nstill chatter\n".to_vec();
        let error = receive(output).expect_err("mid-line marker");
        assert!(error.to_string().contains("closed stdout"));
        assert!(receive(b"".to_vec()).is_err());
    }

    #[test]
    fn missing_marker_is_bounded_and_does_not_hang() {
        struct Endless(Arc<AtomicUsize>);
        impl Read for Endless {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                let count = buffer.len().min(4096);
                buffer[..count].fill(b'x');
                self.0.fetch_add(count, Ordering::SeqCst);
                Ok(count)
            }
        }
        let reads = Arc::new(AtomicUsize::new(0));
        let error = handoff_reader(Endless(reads.clone()))
            .recv_timeout(Duration::from_secs(2))
            .expect("bounded reader")
            .expect_err("missing marker");
        assert!(error.to_string().contains("missing within"));
        assert!(reads.load(Ordering::SeqCst) <= DRAIN_LIMIT + 4096);

        let long_chatter = vec![b'x'; DRAIN_LIMIT + 1];
        assert!(receive(long_chatter).is_err());
    }

    #[test]
    fn ready_line_must_match_the_protocol_exactly() {
        let id = StoreId([7; 16]);
        let socket = "/tmp/handoff.sock";
        let payload = serde_json::to_string(&expected_ready(socket, 42, id, true)).expect("json");
        let ready = parse_handoff_ready(&payload, socket, 42, id, true).expect("ready");
        assert_eq!(ready.store_id, id);
        assert_eq!(ready.max_clients, 16);
        assert_eq!(ready.group_size, Some(8));
        assert_eq!(
            ready.maintenance,
            Some(Maintenance {
                mode: "auto".into(),
                rows: 16,
                interval_ms: 1,
            })
        );
        assert!(parse_handoff_ready("not json", socket, 42, id, true).is_err());
        assert!(parse_handoff_ready(&payload, socket, 41, id, true).is_err());
        assert!(parse_handoff_ready(&payload, socket, 42, id, false).is_err());
        let mut extra: Value = serde_json::from_str(&payload).expect("value");
        extra["extra"] = json!(1);
        assert!(parse_handoff_ready(&extra.to_string(), socket, 42, id, true).is_err());
    }

    #[test]
    fn start_handoff_refuses_existing_log_and_bounds_missing_marker() {
        let dir = tempfile::tempdir().expect("tempdir");
        let log = dir.path().join("handoff.log");
        let socket = dir.path().join("socket");
        let store = dir.path().join("store");
        let id = StoreId([3; 16]);
        // A goals test harness has no engine service fixture and emits no marker.
        let other = std::env::current_exe().unwrap();
        std::fs::write(&log, b"existing").expect("existing log");
        let error = Service::start_handoff(
            &other,
            &store,
            &socket,
            id,
            false,
            &log,
            Instant::now() + Duration::from_secs(2),
        )
        .err()
        .expect("existing log");
        assert!(error.to_string().contains("cannot create"));
        assert_eq!(std::fs::read(&log).expect("log"), b"existing");

        let fresh = dir.path().join("fresh.log");
        let started = Instant::now();
        let error = Service::start_handoff(
            &other,
            &store,
            &socket,
            id,
            false,
            &fresh,
            Instant::now() + Duration::from_secs(2),
        )
        .err()
        .expect("no marker");
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(error.to_string().contains("did not become ready"));
        assert!(!socket.exists());
        let mode = std::os::unix::fs::PermissionsExt::mode(
            &std::fs::metadata(&fresh).expect("fresh log").permissions(),
        );
        assert_eq!(mode & 0o077, 0);
    }
}
