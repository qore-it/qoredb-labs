//! Bounded subprocess, private socket directory and store-artifact helpers.
//! No shell, no PATH lookup and no inherited pipes.

use std::ffi::OsString;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use crate::check_store::process::{self, sha256_file};
use qoredb_goals::GoalError;

use super::protocol::{
    MAX_TIER_MS, Maintenance, Partition, ReadyLine, Tier, accept_tier_read, parse_ready,
    tier_read_mode,
};

pub const INIT_TIMEOUT: Duration = Duration::from_secs(120);
pub const RECOVER_TIMEOUT: Duration = Duration::from_secs(120);
pub const READY_TIMEOUT: Duration = Duration::from_secs(60);
pub const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(15);
const DRAIN_LIMIT: usize = 64 * 1024;
const MAX_SOCKET_BYTES: usize = 107;

pub struct Binary {
    path: PathBuf,
    sha256: String,
    bytes: u64,
}

impl Binary {
    pub fn trust(raw: &str) -> Result<Self, GoalError> {
        let (path, expected) = process::trusted_binary(raw)?;
        let (sha256, bytes) = sha256_file(&path)?;
        if expected != bytes {
            return Err(GoalError::Invalid("binary changed during hashing".into()));
        }
        Ok(Self {
            path,
            sha256,
            bytes,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn artifact(&self) -> super::report::Artifact {
        super::report::Artifact {
            path: self.path.display().to_string(),
            sha256: self.sha256.clone(),
            bytes: self.bytes,
        }
    }

    pub fn verify(&self) -> Result<(), GoalError> {
        let (sha256, bytes) = sha256_file(&self.path)?;
        if sha256 != self.sha256 || bytes != self.bytes {
            return Err(GoalError::Invalid(
                "--bin changed while the benchmark was running".into(),
            ));
        }
        Ok(())
    }
}

/// One bounded direct exec. Stderr is only reported on failure.
pub fn run_json(
    binary: &Path,
    args: &[OsString],
    timeout: Duration,
) -> Result<(serde_json::Value, Duration), GoalError> {
    let started = Instant::now();
    let args = args
        .iter()
        .map(|s| {
            s.to_str()
                .map(str::to_owned)
                .ok_or_else(|| GoalError::Invalid("non-UTF8 argument".into()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let result = process::run(binary, &args, timeout, 0)?;
    Ok((serde_json::from_str(&result.stdout)?, started.elapsed()))
}

fn snippet(text: &str) -> String {
    text.trim().chars().take(2000).collect()
}

/// A private directory that holds only this benchmark's socket files.
pub struct SocketDir {
    path: PathBuf,
}

impl SocketDir {
    pub fn create(work: &Path) -> Result<Self, GoalError> {
        let path = work.join("sockets");
        let mut builder = std::fs::DirBuilder::new();
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
        builder.create(&path).map_err(|error| {
            GoalError::Invalid(format!("cannot create the socket directory: {error}"))
        })?;
        let metadata = std::fs::metadata(&path)?;
        if metadata.mode() & 0o777 != 0o700 {
            return Err(GoalError::Invalid(
                "the socket directory must have mode 0700".into(),
            ));
        }
        if let Some(uid) = current_uid()
            && metadata.uid() != uid
        {
            return Err(GoalError::Invalid(
                "the socket directory must belong to the current user".into(),
            ));
        }
        Ok(Self { path })
    }

    pub fn socket(&self, name: &str) -> Result<PathBuf, GoalError> {
        let path = self.path.join(format!("{name}.sock"));
        let bytes = std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).len();
        if bytes > MAX_SOCKET_BYTES {
            return Err(GoalError::Invalid(format!(
                "socket path is {bytes} bytes; a Unix socket path must be at most {MAX_SOCKET_BYTES}: {}",
                path.display()
            )));
        }
        Ok(path)
    }

    #[cfg(test)]
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }
}

impl Drop for SocketDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.path);
    }
}

fn current_uid() -> Option<u32> {
    std::fs::metadata("/proc/self").ok().map(|meta| meta.uid())
}

pub fn tree_bytes(root: &Path) -> Result<u64, GoalError> {
    let mut total = 0u64;
    let mut entries = 0usize;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            entries += 1;
            if entries > 200_000 {
                return Err(GoalError::Invalid(
                    "store tree exceeds 200,000 entries".into(),
                ));
            }
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                stack.push(entry.path());
            } else if kind.is_file() {
                total = total.saturating_add(entry.metadata()?.len());
            }
        }
    }
    Ok(total)
}

/// A serving child process with bounded readiness, exit and log observation.
pub struct Service {
    child: Child,
    ready: ReadyLine,
    readiness: Duration,
    socket: PathBuf,
    identity: (u64, u64),
    exited: bool,
}

pub struct ServiceOptions {
    pub max_clients: usize,
    pub serial: bool,
    pub group_size: usize,
    pub maintenance: Option<Maintenance>,
    pub partition: Option<Partition>,
    /// External tier directory and policy; both are required together.
    pub tier: Option<(PathBuf, Tier)>,
    /// Verified frame-proof read mode: "whole" (default) or "frame". Requires a
    /// tier binding; `None` leaves the operator default and accepts an older
    /// binary that omits the readiness field.
    pub tier_read: Option<String>,
}

impl Service {
    pub fn start(
        binary: &Path,
        store: &Path,
        socket: &Path,
        options: ServiceOptions,
        log: &Path,
        deadline: Instant,
    ) -> Result<Self, GoalError> {
        let ServiceOptions {
            max_clients,
            serial,
            group_size,
            maintenance,
            partition,
            tier,
            tier_read,
        } = options;
        if let Some(mode) = &tier_read {
            if !tier_read_mode(mode) {
                return Err(GoalError::Invalid(
                    "tier_read must be whole or frame".into(),
                ));
            }
            if tier.is_none() {
                return Err(GoalError::Invalid(
                    "tier_read requires a tier directory".into(),
                ));
            }
        }
        let mut command = Command::new(binary);
        command
            .arg("serve")
            .arg(store)
            .arg("--socket")
            .arg(socket)
            .arg("--max-clients")
            .arg(max_clients.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(File::create(log).map_err(|error| {
                GoalError::Invalid(format!("cannot create {}: {error}", log.display()))
            })?));
        if serial {
            command.arg("--serial");
        }
        if group_size > 1 {
            command.arg("--group-size").arg(group_size.to_string());
        }
        if let Some(policy) = &maintenance {
            command
                .arg("--maintenance")
                .arg(&policy.mode)
                .arg("--maintenance-rows")
                .arg(policy.rows.to_string())
                .arg("--maintenance-ms")
                .arg(policy.interval_ms.to_string());
        }
        if let Some(policy) = &partition {
            command
                .arg("--partition-rows")
                .arg(policy.rows.to_string())
                .arg("--hot-rows")
                .arg(policy.hot_rows.to_string())
                .arg("--partition-ms")
                .arg(policy.interval_ms.to_string());
        }
        if let Some((dir, policy)) = &tier {
            if !(1..=MAX_TIER_MS).contains(&policy.interval_ms) {
                return Err(GoalError::Invalid(
                    "tier interval must be 1..=60000 ms".into(),
                ));
            }
            command.arg("--tier-dir").arg(dir);
            if let Some(mode) = &tier_read {
                command.arg("--tier-read").arg(mode);
            }
            if policy.paused {
                command.arg("--tier-paused");
            } else {
                command.arg("--tier-ms").arg(policy.interval_ms.to_string());
            }
        }
        let started = Instant::now();
        let mut child = command.spawn().map_err(|error| {
            GoalError::Invalid(format!("cannot start {} serve: {error}", binary.display()))
        })?;
        let stdout = child.stdout.take().expect("piped");
        let receiver = readiness_reader(stdout);
        let timeout = deadline
            .saturating_duration_since(Instant::now())
            .min(READY_TIMEOUT);
        let line = match receiver.recv_timeout(timeout) {
            Ok(Ok(line)) => line,
            Ok(Err(error)) => {
                terminate(&mut child);
                return Err(describe_failure(binary, log, error.to_string(), &mut child));
            }
            Err(_) => {
                terminate(&mut child);
                return Err(describe_failure(
                    binary,
                    log,
                    format!("no readiness line within {} s", timeout.as_secs()),
                    &mut child,
                ));
            }
        };
        let ready = match parse_ready(&line) {
            Ok(ready) => ready,
            Err(error) => {
                terminate(&mut child);
                return Err(describe_failure(binary, log, error.to_string(), &mut child));
            }
        };
        let meta = match socket.symlink_metadata() {
            Ok(meta)
                if meta.file_type().is_socket()
                    && ready.serial == serial
                    && match &maintenance {
                        Some(policy) => ready.maintenance.as_ref() == Some(policy),
                        None => ready.maintenance.as_ref().is_none_or(|m| m.mode == "off"),
                    }
                    && match &partition {
                        Some(policy) => ready.partition.as_ref() == Some(policy),
                        None => ready.partition.is_none(),
                    }
                    && match &tier {
                        Some((_, policy)) => ready.tier.as_ref() == Some(policy),
                        None => ready.tier.is_none(),
                    }
                    && match &tier_read {
                        Some(mode) => accept_tier_read(Some(mode), ready.tier_read.as_deref()),
                        None => accept_tier_read(None, ready.tier_read.as_deref()),
                    }
                    && ready.group_size.unwrap_or(1) == group_size
                    && ready.max_clients == max_clients =>
            {
                meta
            }
            _ => {
                terminate(&mut child);
                return Err(GoalError::Invalid(
                    "wrong serving mode, connection limit or endpoint".into(),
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

    pub fn ready(&self) -> &ReadyLine {
        &self.ready
    }

    pub fn readiness(&self) -> Duration {
        self.readiness
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// Waits for a graceful exit. Returns `None` when it had to be killed.
    pub fn await_exit(&mut self, timeout: Duration) -> Result<Option<ExitStatus>, GoalError> {
        if self.exited {
            return Ok(None);
        }
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = self.child.try_wait()? {
                self.exited = true;
                return Ok(Some(status));
            }
            if Instant::now() >= deadline {
                self.kill()?;
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// True when the process was still running and is now dead.
    pub fn kill(&mut self) -> Result<bool, GoalError> {
        if self.exited {
            return Ok(false);
        }
        if self.child.try_wait()?.is_some() {
            self.exited = true;
            return Ok(false);
        }
        self.child.kill()?;
        let status = self.child.wait()?;
        self.exited = true;
        Ok(status.signal() == Some(9))
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        if !self.exited {
            let _ = self.child.kill();
            let _ = self.child.wait();
            self.exited = true;
        }
        if let Ok(meta) = self.socket.symlink_metadata()
            && meta.file_type().is_socket()
            && self.identity == (meta.dev(), meta.ino())
        {
            let _ = std::fs::remove_file(&self.socket);
        }
    }
}

fn terminate(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn describe_failure(binary: &Path, log: &Path, cause: String, child: &mut Child) -> GoalError {
    let tail = File::open(log)
        .ok()
        .and_then(|file| {
            let mut text = String::new();
            file.take(DRAIN_LIMIT as u64)
                .read_to_string(&mut text)
                .ok()
                .map(|_| text)
        })
        .map(|text| snippet(&text))
        .unwrap_or_default();
    let status = child
        .try_wait()
        .ok()
        .flatten()
        .map(|status| format!("{:?}", status.code()))
        .unwrap_or_else(|| "running".into());
    GoalError::Invalid(format!(
        "{} serve did not become ready: {cause} (exit {status}); stderr: {tail}",
        binary.display()
    ))
}

fn readiness_reader(stdout: impl Read + Send + 'static) -> Receiver<Result<String, GoalError>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout.take(DRAIN_LIMIT as u64 + 1));
        let mut line = String::new();
        let mut sent = false;
        let mut total = 0usize;
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(read) => {
                    total += read;
                    if total > DRAIN_LIMIT {
                        break;
                    }
                    if sent || line.trim().is_empty() {
                        continue;
                    }
                    if line.len() > DRAIN_LIMIT {
                        let _ =
                            tx.send(Err(GoalError::Invalid("readiness line is too long".into())));
                    } else {
                        let _ = tx.send(Ok(line.trim().to_string()));
                    }
                    sent = true;
                }
                Err(error) => {
                    let _ = tx.send(Err(GoalError::Io(error)));
                    break;
                }
            }
        }
        if !sent {
            let _ = tx.send(Err(GoalError::Invalid(
                "service closed stdout before readiness".into(),
            )));
        }
    });
    rx
}

#[cfg(test)]
mod tests;
