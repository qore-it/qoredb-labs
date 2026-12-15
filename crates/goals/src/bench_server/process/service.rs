//! Serving child process, bounded readiness, exit and log observation.
use std::fs::File;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use qoredb_goals::GoalError;

use readiness::{describe_failure, readiness_reader};

use super::super::protocol::{
    DEFAULT_TIER_CACHE_BYTES, MAX_TIER_CACHE_BYTES, MAX_TIER_MS, MIN_TIER_CACHE_BYTES, Maintenance,
    Mirror, MirrorOptions, Partition, ReadyLine, TIER_READ_AUTO, Tier, accept_readiness,
    accept_switch, parse_ready,
};

pub const INIT_TIMEOUT: Duration = Duration::from_secs(120);
pub const RECOVER_TIMEOUT: Duration = Duration::from_secs(120);
pub const READY_TIMEOUT: Duration = Duration::from_secs(60);
pub const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(15);
const DRAIN_LIMIT: usize = 64 * 1024;
mod readiness;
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
    /// Verified frame-proof read mode: "whole" (default), "frame" or "auto".
    /// Requires a tier binding; `None` leaves the operator default and accepts
    /// an older binary that omits the readiness field.
    pub tier_read: Option<String>,
    /// Transient proof-cache budget; only `auto` accepts it and the readiness
    /// line reports the effective value.
    pub tier_cache_bytes: Option<usize>,
}

/// A second protected copy of the externally routed prefix. The interval and
/// prefix cap are optional so the operator defaults stay observable.
pub struct MirrorBinding<'a> {
    pub dir: &'a Path,
    pub options: MirrorOptions,
}

/// How a routed prefix is copied: none, a mirror or a rotated pool.
enum CopyRoute<'a> {
    None,
    Mirror(&'a Path, MirrorOptions),
    Pool,
    /// Four coded groups; `compact` selects `--compact-frames` as well.
    Code(bool),
    /// The opt-in compact frame codec; the flag enables a pool if requested.
    Compact(bool),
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
        Self::start_with(
            binary,
            store,
            socket,
            options,
            CopyRoute::None,
            log,
            deadline,
        )
    }

    /// Start with an explicit mirror directory; the tier binding is required.
    pub fn start_mirrored(
        binary: &Path,
        store: &Path,
        socket: &Path,
        options: ServiceOptions,
        mirror: MirrorBinding<'_>,
        log: &Path,
        deadline: Instant,
    ) -> Result<Self, GoalError> {
        Self::start_with(
            binary,
            store,
            socket,
            options,
            CopyRoute::Mirror(mirror.dir, mirror.options),
            log,
            deadline,
        )
    }

    /// Start with a caller-provisioned pool; `options.tier` names its directory
    /// and policy and is passed as `--tier-pool` instead of `--tier-dir`.
    pub fn start_pool(
        binary: &Path,
        store: &Path,
        socket: &Path,
        options: ServiceOptions,
        log: &Path,
        deadline: Instant,
    ) -> Result<Self, GoalError> {
        Self::start_with(
            binary,
            store,
            socket,
            options,
            CopyRoute::Pool,
            log,
            deadline,
        )
    }

    /// Start with the four-group coding; `options.tier` names the eight slot
    /// directories and policy and is passed as `--tier-code`, and `compact`
    /// adds `--compact-frames` (which requires partition rows).
    pub fn start_code(
        binary: &Path,
        store: &Path,
        socket: &Path,
        options: ServiceOptions,
        compact: bool,
        log: &Path,
        deadline: Instant,
    ) -> Result<Self, GoalError> {
        Self::start_with(
            binary,
            store,
            socket,
            options,
            CopyRoute::Code(compact),
            log,
            deadline,
        )
    }

    /// Start with the opt-in compact frame codec; `pool` selects `--tier-pool`
    /// over `--tier-dir`, and `options.partition` is required.
    pub fn start_compacting(
        binary: &Path,
        store: &Path,
        socket: &Path,
        options: ServiceOptions,
        pool: bool,
        log: &Path,
        deadline: Instant,
    ) -> Result<Self, GoalError> {
        Self::start_with(
            binary,
            store,
            socket,
            options,
            CopyRoute::Compact(pool),
            log,
            deadline,
        )
    }

    fn start_with(
        binary: &Path,
        store: &Path,
        socket: &Path,
        options: ServiceOptions,
        route: CopyRoute<'_>,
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
            tier_cache_bytes,
        } = options;
        let mirror = match route {
            CopyRoute::Mirror(dir, options) => Some((dir, options)),
            CopyRoute::None | CopyRoute::Pool | CopyRoute::Code(_) | CopyRoute::Compact(_) => None,
        };
        let code = matches!(route, CopyRoute::Code(_));
        let pool = matches!(route, CopyRoute::Pool | CopyRoute::Compact(true));
        let compact = matches!(route, CopyRoute::Compact(_) | CopyRoute::Code(true));
        if compact && partition.is_none() {
            return Err(GoalError::Invalid(
                "compact frames requires partition rows".into(),
            ));
        }
        if let Some((_, options)) = mirror {
            if tier.is_none() {
                return Err(GoalError::Invalid(
                    "a mirror directory requires a tier directory".into(),
                ));
            }
            if !options.validate() {
                return Err(GoalError::Invalid(
                    "mirror interval must be 1..=60000 ms and the cap must be positive".into(),
                ));
            }
        }
        if pool {
            if tier.is_none() {
                return Err(GoalError::Invalid(
                    "a pool requires its directory and tier policy".into(),
                ));
            }
            if mirror.is_some() {
                return Err(GoalError::Invalid(
                    "--mirror-dir cannot be combined with --tier-pool".into(),
                ));
            }
        }
        if code {
            if tier.is_none() {
                return Err(GoalError::Invalid(
                    "coded groups require their directory and tier policy".into(),
                ));
            }
            if mirror.is_some() || pool {
                return Err(GoalError::Invalid(
                    "--tier-code cannot be combined with --mirror-dir or --tier-pool".into(),
                ));
            }
        }
        if let Some(mode) = &tier_read {
            if !super::super::protocol::tier_read_mode(mode) {
                return Err(GoalError::Invalid(
                    "tier_read must be whole, frame or auto".into(),
                ));
            }
            if tier.is_none() {
                return Err(GoalError::Invalid(
                    "tier_read requires a tier directory".into(),
                ));
            }
        }
        let cache_bytes = match tier_read.as_deref() {
            Some(TIER_READ_AUTO) => {
                let bytes = tier_cache_bytes.unwrap_or(DEFAULT_TIER_CACHE_BYTES);
                if !(MIN_TIER_CACHE_BYTES..=MAX_TIER_CACHE_BYTES).contains(&bytes) {
                    return Err(GoalError::Invalid(
                        "tier cache bytes must be 1..=16777216".into(),
                    ));
                }
                Some(bytes)
            }
            _ if tier_cache_bytes.is_some() => {
                return Err(GoalError::Invalid(
                    "tier_cache_bytes requires tier_read auto".into(),
                ));
            }
            _ => None,
        };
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
        if compact {
            command.arg("--compact-frames");
        }
        if let Some((dir, policy)) = &tier {
            if !(1..=MAX_TIER_MS).contains(&policy.interval_ms) {
                return Err(GoalError::Invalid(
                    "tier interval must be 1..=60000 ms".into(),
                ));
            }
            let flag = if code {
                "--tier-code"
            } else if pool {
                "--tier-pool"
            } else {
                "--tier-dir"
            };
            command.arg(flag).arg(dir);
            if let Some(mode) = &tier_read {
                command.arg("--tier-read").arg(mode);
                if let Some(bytes) = tier_cache_bytes {
                    command.arg("--tier-cache-bytes").arg(bytes.to_string());
                }
            }
            if policy.paused {
                command.arg("--tier-paused");
            } else {
                command.arg("--tier-ms").arg(policy.interval_ms.to_string());
            }
        }
        if let Some((dir, options)) = mirror {
            command.arg("--mirror-dir").arg(dir);
            if let Some(interval_ms) = options.interval_ms {
                command.arg("--mirror-ms").arg(interval_ms.to_string());
            }
            if let Some(max_bytes) = options.max_bytes {
                command.arg("--mirror-max-bytes").arg(max_bytes.to_string());
            }
        }
        let echoed_mirror: Option<Mirror> = mirror.map(|(_, options)| options.effective());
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
                    && accept_readiness(
                        &ready,
                        tier.as_ref().map(|(_, policy)| policy),
                        tier_read.as_deref(),
                        cache_bytes,
                        echoed_mirror.as_ref(),
                    )
                    && accept_switch(pool, ready.tier_pool)
                    && accept_switch(code, ready.tier_code)
                    && accept_switch(compact, ready.compact_frames)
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
