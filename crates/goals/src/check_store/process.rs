//! Bounded local process execution. No shell, no PATH lookup, no unbounded pipes.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use qoredb_goals::GoalError;
use sha2::{Digest, Sha256};

const STDOUT_LIMIT: usize = 16 * 1024 * 1024;
const STDERR_LIMIT: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Default)]
pub struct Meter {
    pub commands: u64,
    pub total_ms: u64,
    pub max_ms: u64,
}

impl Meter {
    pub fn record(&mut self, elapsed_ms: u64) {
        self.commands += 1;
        self.total_ms = self.total_ms.saturating_add(elapsed_ms);
        self.max_ms = self.max_ms.max(elapsed_ms);
    }
}

pub struct Raw {
    pub stdout: String,
    pub stderr: String,
    pub elapsed_ms: u64,
}

pub(crate) fn run(
    binary: &Path,
    args: &[String],
    timeout: Duration,
    expected: i32,
) -> Result<Raw, GoalError> {
    let started = Instant::now();
    let mut child = Command::new(binary)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| GoalError::Invalid(format!("cannot run {}: {error}", binary.display())))?;
    let stdout = capture(child.stdout.take().expect("piped"), STDOUT_LIMIT);
    let stderr = capture(child.stderr.take().expect("piped"), STDERR_LIMIT);
    let deadline = started + timeout;
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(GoalError::Io(error));
            }
        }
        if Instant::now() >= deadline {
            timed_out = true;
            let _ = child.kill();
            break child.wait().map_err(GoalError::Io)?;
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    let elapsed_ms = started.elapsed().as_millis() as u64;
    if timed_out {
        return Err(GoalError::Invalid(format!(
            "{} timed out after {} ms",
            binary.display(),
            timeout.as_millis()
        )));
    }
    let stdout = receive(stdout, deadline)?;
    let stderr = receive(stderr, deadline)?;
    let stderr_text = String::from_utf8_lossy(&stderr).into_owned();
    if status.code() != Some(expected) {
        return Err(GoalError::Invalid(format!(
            "{} {} expected exit {expected}, got {:?}; stderr: {}",
            binary.display(),
            args.join(" "),
            status.code(),
            snippet(&stderr_text)
        )));
    }
    let stdout = String::from_utf8(stdout)
        .map_err(|_| GoalError::Invalid("command stdout is not UTF-8".into()))?;
    Ok(Raw {
        stdout,
        stderr: stderr_text,
        elapsed_ms,
    })
}

/// Run one command whose stdout is exactly one JSON value. A `point` miss is
/// the JSON value `null`, so values other than objects are valid here.
pub fn run_json(
    meter: &mut Meter,
    binary: &Path,
    args: &[String],
    timeout: Duration,
    expected: i32,
) -> Result<(serde_json::Value, u64), GoalError> {
    let start = Instant::now();
    let result = run(binary, args, timeout, expected);
    meter.record(start.elapsed().as_millis() as u64);
    let raw = result?;
    let text = raw.stdout.trim();
    if text.is_empty() {
        return Err(GoalError::Invalid(format!(
            "{} printed no JSON",
            args.first().map(String::as_str).unwrap_or("command")
        )));
    }
    let value: serde_json::Value = serde_json::from_str(text).map_err(|error| {
        GoalError::Invalid(format!(
            "command output is not one JSON object: {error}; stderr: {}",
            snippet(&raw.stderr)
        ))
    })?;
    Ok((value, raw.elapsed_ms))
}

pub fn trusted_binary(raw: &str) -> Result<(PathBuf, u64), GoalError> {
    let path = Path::new(raw);
    if path.components().count() < 2 {
        return Err(GoalError::Invalid(
            "--bin must be an explicit path to the trusted local qoredb binary".into(),
        ));
    }
    let canonical = path
        .canonicalize()
        .map_err(|error| GoalError::Invalid(format!("--bin: {error}")))?;
    let metadata = std::fs::metadata(&canonical)?;
    if !metadata.is_file() {
        return Err(GoalError::Invalid("--bin is not a regular file".into()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(GoalError::Invalid("--bin is not executable".into()));
        }
    }
    Ok((canonical, metadata.len()))
}

pub fn sha256_file(path: &Path) -> Result<(String, u64), GoalError> {
    let mut file = File::open(path)?;
    let mut buffer = vec![0u8; 128 * 1024];
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        total += read as u64;
    }
    Ok((hex(&hasher.finalize()), total))
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn capture(reader: impl Read + Send + 'static, limit: usize) -> Receiver<std::io::Result<Vec<u8>>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = reader
            .take(limit as u64 + 1)
            .read_to_end(&mut bytes)
            .and_then(|n| {
                if n > limit {
                    Err(std::io::Error::other("command output over byte limit"))
                } else {
                    Ok(bytes)
                }
            });
        let _ = tx.send(result);
    });
    rx
}

fn receive(
    rx: Receiver<std::io::Result<Vec<u8>>>,
    deadline: Instant,
) -> Result<Vec<u8>, GoalError> {
    rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| GoalError::Invalid("command pipe failed to close in time".into()))?
        .map_err(GoalError::Io)
}

fn snippet(text: &str) -> String {
    text.trim().chars().take(2000).collect()
}
