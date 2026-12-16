//! Process and store harness for `qoredb serve` tests. Only the operator
//! binary is exercised; the child is killed on every failure path.

use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::Value;

pub const BIN: &str = env!("CARGO_BIN_EXE_qoredb");

pub fn workspace() -> tempfile::TempDir {
    let temp = tempfile::tempdir().expect("tempdir");
    set_mode(temp.path(), 0o700);
    temp
}

pub fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .unwrap_or_else(|error| panic!("chmod {} to {mode:o}: {error}", path.display()));
}

pub fn run_cli(args: &[&str]) -> Output {
    Command::new(BIN)
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("run qoredb {args:?}: {error}"))
}

pub fn stdout_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "stdout was not one JSON value: {error}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

pub fn assert_success(output: &Output, label: &str) {
    assert!(
        output.status.success(),
        "{label} failed: {}\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

pub fn create_store(root: &Path) -> Value {
    let root = root.to_str().expect("utf-8 path");
    let output = run_cli(&["init", root]);
    assert_success(&output, "qoredb init");
    stdout_json(&output)["info"].clone()
}

pub fn init_store(temp: &tempfile::TempDir) -> (PathBuf, Value) {
    let root = temp.path().join("store");
    let info = create_store(&root);
    assert_eq!(info["head"], 0);
    assert_eq!(info["events"], 0);
    assert_store_id(&info["store_id"]);
    (root, info)
}

pub fn status_store(root: &Path) -> Value {
    let output = run_cli(&["status", root.to_str().expect("utf-8 path")]);
    assert_success(&output, "qoredb status");
    stdout_json(&output)
}

pub fn recover(root: &Path) -> Value {
    let output = run_cli(&["recover", root.to_str().expect("utf-8 path")]);
    assert_success(&output, "qoredb recover");
    stdout_json(&output)
}

pub fn assert_store_id(value: &Value) {
    let bytes = value
        .as_array()
        .unwrap_or_else(|| panic!("store_id must be a byte array, got {value}"));
    assert_eq!(bytes.len(), 16, "store_id must be 16 bytes, got {value}");
    for byte in bytes {
        assert!(
            byte.as_u64().is_some_and(|value| value < 256),
            "store_id byte is not 0..=255: {value}"
        );
    }
}

#[derive(Clone, Debug)]
pub struct ServeSpec {
    pub root: PathBuf,
    pub socket: PathBuf,
    pub max_clients: Option<u32>,
    pub group_size: Option<u32>,
    pub idle_ms: Option<u64>,
    pub serial: bool,
    pub maintenance: Option<&'static str>,
    pub maintenance_rows: Option<u32>,
    pub maintenance_ms: Option<u64>,
    pub partition: Option<(usize, u64, u64)>,
    pub tier: Option<(PathBuf, Option<u64>, bool)>,
    pub tier_read: Option<&'static str>,
    pub tier_cache_bytes: Option<u64>,
    pub share_proofs: bool,
    pub extra: Vec<OsString>,
}

impl ServeSpec {
    pub fn new(root: &Path, socket: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            socket: socket.to_path_buf(),
            max_clients: None,
            group_size: None,
            idle_ms: None,
            serial: false,
            maintenance: None,
            maintenance_rows: None,
            maintenance_ms: None,
            partition: None,
            tier: None,
            tier_read: None,
            tier_cache_bytes: None,
            share_proofs: false,
            extra: Vec::new(),
        }
    }

    pub fn tier(mut self, directory: &Path, milliseconds: Option<u64>, paused: bool) -> Self {
        self.tier = Some((directory.to_path_buf(), milliseconds, paused));
        self
    }

    pub fn tier_read(mut self, mode: &'static str) -> Self {
        self.tier_read = Some(mode);
        self
    }

    pub fn tier_cache_bytes(mut self, bytes: u64) -> Self {
        self.tier_cache_bytes = Some(bytes);
        self
    }

    pub fn share_proofs(mut self) -> Self {
        self.share_proofs = true;
        self
    }
    pub fn maintenance(mut self, mode: &'static str) -> Self {
        self.maintenance = Some(mode);
        self
    }

    pub fn partition(mut self, rows: usize, hot_rows: u64, interval_ms: u64) -> Self {
        self.partition = Some((rows, hot_rows, interval_ms));
        self
    }

    pub fn maintenance_rows(mut self, rows: u32) -> Self {
        self.maintenance_rows = Some(rows);
        self
    }

    pub fn maintenance_ms(mut self, milliseconds: u64) -> Self {
        self.maintenance_ms = Some(milliseconds);
        self
    }

    pub fn max_clients(mut self, clients: u32) -> Self {
        self.max_clients = Some(clients);
        self
    }

    pub fn idle_ms(mut self, milliseconds: u64) -> Self {
        self.idle_ms = Some(milliseconds);
        self
    }

    pub fn group(mut self, width: u32) -> Self {
        self.group_size = Some(width);
        self
    }

    pub fn serial(mut self) -> Self {
        self.serial = true;
        self
    }

    fn argv(&self) -> Vec<OsString> {
        let mut argv: Vec<OsString> = vec![
            "serve".into(),
            self.root.clone().into(),
            "--socket".into(),
            self.socket.clone().into(),
        ];
        if let Some(clients) = self.max_clients {
            argv.push("--max-clients".into());
            argv.push(clients.to_string().into());
        }
        if let Some(milliseconds) = self.idle_ms {
            argv.push("--idle-ms".into());
            argv.push(milliseconds.to_string().into());
        }
        if let Some(width) = self.group_size {
            argv.push("--group-size".into());
            argv.push(width.to_string().into());
        }
        if self.serial {
            argv.push("--serial".into());
        }
        if let Some(mode) = self.maintenance {
            argv.push("--maintenance".into());
            argv.push(mode.into());
        }
        if let Some(rows) = self.maintenance_rows {
            argv.push("--maintenance-rows".into());
            argv.push(rows.to_string().into());
        }
        if let Some(milliseconds) = self.maintenance_ms {
            argv.push("--maintenance-ms".into());
            argv.push(milliseconds.to_string().into());
        }
        if let Some((rows, hot, ms)) = self.partition {
            argv.extend([
                format!("--partition-rows={rows}").into(),
                format!("--hot-rows={hot}").into(),
                format!("--partition-ms={ms}").into(),
            ]);
        }
        if let Some((directory, milliseconds, paused)) = &self.tier {
            argv.push("--tier-dir".into());
            argv.push(directory.clone().into());
            if let Some(milliseconds) = milliseconds {
                argv.push("--tier-ms".into());
                argv.push(milliseconds.to_string().into());
            }
            if *paused {
                argv.push("--tier-paused".into());
            }
        }
        if let Some(mode) = self.tier_read {
            argv.push("--tier-read".into());
            argv.push(mode.into());
        }
        if let Some(bytes) = self.tier_cache_bytes {
            argv.push("--tier-cache-bytes".into());
            argv.push(bytes.to_string().into());
        }
        if self.share_proofs {
            argv.push("--share-proofs".into());
        }
        argv.extend(self.extra.iter().cloned());
        argv
    }
}

struct Launch {
    child: Child,
    socket: PathBuf,
    ready_rx: mpsc::Receiver<(std::io::Result<usize>, String)>,
    stdout_log: Arc<Mutex<String>>,
    stderr_log: Arc<Mutex<String>>,
    stdout_thread: JoinHandle<()>,
    stderr_thread: JoinHandle<()>,
}

fn append(log: &Mutex<String>, text: &str) {
    log.lock()
        .unwrap_or_else(|error| error.into_inner())
        .push_str(text);
}

fn log_text(log: &Arc<Mutex<String>>) -> String {
    log.lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

fn launch(spec: &ServeSpec) -> Launch {
    let mut child = Command::new(BIN)
        .args(spec.argv())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| panic!("spawn qoredb serve: {error}"));
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let stdout_log = Arc::new(Mutex::new(String::new()));
    let stderr_log = Arc::new(Mutex::new(String::new()));
    let (ready_tx, ready_rx) = mpsc::channel();

    let log = Arc::clone(&stdout_log);
    let stdout_thread = thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        let read = reader.read_line(&mut line);
        append(&log, &line);
        let _ = ready_tx.send((read, line));
        let mut rest = String::new();
        let _ = reader.read_to_string(&mut rest);
        append(&log, &rest);
    });

    let log = Arc::clone(&stderr_log);
    let stderr_thread = thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        let mut buffer = [0u8; 4096];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(read) => append(&log, &String::from_utf8_lossy(&buffer[..read])),
            }
        }
    });

    Launch {
        child,
        socket: spec.socket.clone(),
        ready_rx,
        stdout_log,
        stderr_log,
        stdout_thread,
        stderr_thread,
    }
}

pub struct Server {
    pub ready: Value,
    pub socket: PathBuf,
    child: Option<Child>,
    stdout_log: Arc<Mutex<String>>,
    stderr_log: Arc<Mutex<String>>,
    stdout_thread: Option<JoinHandle<()>>,
    stderr_thread: Option<JoinHandle<()>>,
}

impl Server {
    pub fn start(spec: &ServeSpec) -> Server {
        let launch = launch(spec);
        let mut server = Server {
            ready: Value::Null,
            socket: launch.socket,
            child: Some(launch.child),
            stdout_log: launch.stdout_log,
            stderr_log: launch.stderr_log,
            stdout_thread: Some(launch.stdout_thread),
            stderr_thread: Some(launch.stderr_thread),
        };
        let (read, line) = match launch.ready_rx.recv_timeout(Duration::from_secs(30)) {
            Ok(pair) => pair,
            Err(RecvTimeoutError::Timeout) => server.fail("serve did not report readiness in 30s"),
            Err(RecvTimeoutError::Disconnected) => {
                server.fail("serve readiness reader stopped unexpectedly")
            }
        };
        if let Err(error) = read {
            server.fail(format!("serve stdout was unreadable: {error}"));
        }
        let line = line.trim();
        if line.is_empty() {
            let status = server.wait_exit(Duration::from_secs(10));
            panic!(
                "serve exited before reporting readiness: {status}; stderr: {}",
                server.stderr_text()
            );
        }
        let ready: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(error) => server.fail(format!("readiness line is not JSON ({error}): {line}")),
        };
        if ready["ready"].as_bool() != Some(true) {
            server.fail(format!("readiness line does not say ready: {ready}"));
        }
        if ready["v"].as_u64() != Some(1) {
            server.fail(format!("readiness line version is not 1: {ready}"));
        }
        if !ready["store_id"].is_array() {
            server.fail(format!("readiness line has no store_id: {ready}"));
        }
        if !server.socket.exists() {
            server.fail(format!(
                "serve reported readiness without binding {}",
                server.socket.display()
            ));
        }
        assert_store_id(&ready["store_id"]);
        server.ready = ready;
        server
    }

    pub fn start_expect_exit(spec: &ServeSpec, timeout: Duration) -> FailedRun {
        let launch = launch(spec);
        let mut server = Server {
            ready: Value::Null,
            socket: launch.socket,
            child: Some(launch.child),
            stdout_log: launch.stdout_log,
            stderr_log: launch.stderr_log,
            stdout_thread: Some(launch.stdout_thread),
            stderr_thread: Some(launch.stderr_thread),
        };
        let status = server.wait_exit(timeout);
        FailedRun {
            status,
            stdout: server.stdout_text(),
            stderr: server.stderr_text(),
        }
    }

    pub fn wait_exit(&mut self, timeout: Duration) -> ExitStatus {
        let deadline = Instant::now() + timeout;
        loop {
            let waited = self
                .child
                .as_mut()
                .expect("server child present")
                .try_wait()
                .expect("try_wait serve");
            if let Some(status) = waited {
                self.child = None;
                self.join_threads();
                return status;
            }
            if Instant::now() >= deadline {
                let stderr = self.stderr_text();
                self.terminate();
                panic!("serve did not exit within {timeout:?}; stderr: {stderr}");
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn kill(&mut self) -> ExitStatus {
        let mut child = self.child.take().expect("server child present");
        let _ = child.kill();
        let status = child.wait().expect("wait for killed serve");
        self.join_threads();
        status
    }

    pub fn is_running(&mut self) -> bool {
        match self.child.as_mut() {
            Some(child) => child.try_wait().expect("try_wait serve").is_none(),
            None => false,
        }
    }

    pub fn stdout_text(&self) -> String {
        log_text(&self.stdout_log)
    }

    pub fn stderr_text(&self) -> String {
        log_text(&self.stderr_log)
    }

    fn fail(&mut self, message: impl Into<String>) -> ! {
        let message = message.into();
        let stderr = self.stderr_text();
        self.terminate();
        panic!("{message}; stderr: {stderr}")
    }

    fn terminate(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.join_threads();
    }

    fn join_threads(&mut self) {
        if let Some(handle) = self.stdout_thread.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.stderr_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.terminate();
    }
}

pub struct FailedRun {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}
