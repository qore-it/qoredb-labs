//! Serving child process, bounded readiness, exit and log observation.
use std::fs::File;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use qoredb_goals::GoalError;

use exit::terminate;
use readiness::{describe_failure, readiness_reader};

use super::super::protocol::{
    DEFAULT_TIER_CACHE_BYTES, MAX_TIER_CACHE_BYTES, MAX_TIER_MS, MIN_TIER_CACHE_BYTES, Maintenance,
    Mirror, MirrorOptions, Partition, ReadyLine, TIER_READ_AUTO, TIER_READ_FRAME, Tier,
    accept_code_extent_ranges, accept_code_placement, accept_code_scrub, accept_code_scrub_workers,
    accept_packing, accept_readiness, accept_share_proofs, accept_switch, parse_ready,
};

pub const INIT_TIMEOUT: Duration = Duration::from_secs(120);
pub const RECOVER_TIMEOUT: Duration = Duration::from_secs(120);
pub const READY_TIMEOUT: Duration = Duration::from_secs(60);
pub const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(15);
const DRAIN_LIMIT: usize = 64 * 1024;
mod exit;
mod launch;
mod readiness;
mod route;
pub use launch::{ExtentBinding, MirrorBinding, PackingBinding, PlacementBinding, ProofBinding};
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
/// How a routed prefix is copied: none, a mirror or a rotated pool.
enum CopyRoute<'a> {
    Local(Option<usize>),
    Mirror(&'a Path, MirrorOptions),
    Pool,
    /// Four coded groups; `compact` selects `--compact-frames` as well.
    Code(bool),
    /// The opt-in compact frame codec; the flag enables a pool if requested.
    Compact(bool),
    /// Sealed-frame packing behind `--compact-frames`; `route` picks the flag.
    Packing {
        mode: &'a str,
        route: &'a str,
    },
    /// Verified frame reads over one external route with optional proof sharing.
    Proofs {
        route: &'a str,
        packing: Option<&'a str>,
        shared: bool,
    },
    /// A coded binding with an explicit placement policy.
    Placement {
        mode: &'a str,
        packing: Option<&'a str>,
        shared: bool,
    },
    /// A coded binding with the automatic scrub interval.
    Scrub(u64),
    /// A coded binding whose sealed ranges are grouped into immutable extents,
    /// with the optional placement policy, sealing representation, shared
    /// proofs and the bounded batched parallel scrub.
    Extents {
        width: Option<usize>,
        placement: Option<&'a str>,
        packing: Option<&'a str>,
        shared: bool,
        scrub: Option<u64>,
        batch: usize,
        lanes: usize,
        /// Opt-in copy-on-write replacement of one damaged extent file.
        reflink: bool,
    },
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
            CopyRoute::Local(None),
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
        let (packing, packing_route, placement, proofs, shared) = match route {
            CopyRoute::Packing { mode, route } => (Some(mode), Some(route), None, false, false),
            CopyRoute::Proofs {
                route,
                packing,
                shared,
            } => (packing, Some(route), None, true, shared),
            CopyRoute::Placement {
                mode,
                packing,
                shared,
            } => (packing, Some("code"), Some(mode), true, shared),
            CopyRoute::Extents {
                placement,
                packing,
                shared,
                ..
            } => (packing, Some("code"), placement, shared, shared),
            _ => (None, None, None, false, false),
        };
        let scrub = match route {
            CopyRoute::Scrub(interval_ms) => Some(interval_ms),
            CopyRoute::Extents { scrub, .. } => scrub,
            _ => None,
        };
        let extent = match route {
            CopyRoute::Extents {
                width,
                scrub,
                batch,
                lanes,
                ..
            } => Some((width, scrub, batch, lanes)),
            _ => None,
        };
        let reflink = matches!(route, CopyRoute::Extents { reflink: true, .. });
        let mirror = match route {
            CopyRoute::Mirror(dir, options) => Some((dir, options)),
            _ => None,
        };
        let code = matches!(route, CopyRoute::Code(_) | CopyRoute::Scrub(_))
            || packing_route == Some("code");
        let pool = matches!(route, CopyRoute::Pool | CopyRoute::Compact(true))
            || packing_route == Some("pool");
        let compact =
            matches!(route, CopyRoute::Compact(_) | CopyRoute::Code(true)) || packing.is_some();
        if compact && partition.is_none() {
            return Err(GoalError::Invalid(
                "compact frames requires partition rows".into(),
            ));
        }
        if let Some(mode) = packing {
            route::packing(mode, packing_route, tier.is_some())?;
        }
        if let Some(mode) = placement {
            route::code_placement(mode, code)?;
        }
        if proofs {
            let route = packing_route.ok_or_else(|| {
                GoalError::Invalid("a proof binding needs its external route".into())
            })?;
            route::proofs(route, tier.is_some())?;
            if shared && !matches!(tier_read.as_deref(), Some(TIER_READ_FRAME | TIER_READ_AUTO)) {
                return Err(GoalError::Invalid(
                    "share proofs requires the frame or auto read mode".into(),
                ));
            }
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
        if let Some(milliseconds) = scrub {
            if !super::super::protocol::scrub_interval(milliseconds) {
                return Err(GoalError::Invalid(
                    "code scrub interval must be 1..=60000 ms".into(),
                ));
            }
            if tier.is_none() {
                return Err(GoalError::Invalid(
                    "code scrub requires the coded route".into(),
                ));
            }
        }
        let (width, batch, lanes) = match extent {
            Some((width, _, batch, lanes)) => {
                route::extents(width)?;
                route::scrub_workers(scrub, batch, lanes)?;
                (width, batch, lanes)
            }
            None => (None, 1, 1),
        };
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
        if let CopyRoute::Local(Some(cache)) = route {
            command.arg("--cache-bytes").arg(cache.to_string());
        }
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
        if let Some(flag) = packing.and_then(route::flag) {
            command.arg("--frame-packing").arg(flag);
        }
        if shared {
            command.arg("--share-proofs");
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
            if let Some(mode) = placement {
                command.arg("--code-placement").arg(mode);
            }
            if let Some(milliseconds) = scrub {
                command.arg("--code-scrub-ms").arg(milliseconds.to_string());
            }
            if let Some(width) = width {
                command.arg("--code-extent-ranges").arg(width.to_string());
            }
            if reflink {
                command.arg("--reflink-repair");
            }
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
        if batch > 1 {
            command.arg("--code-scrub-batch").arg(batch.to_string());
        }
        if lanes > 1 {
            command.arg("--code-scrub-lanes").arg(lanes.to_string());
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
                    && accept_packing(packing, ready.frame_packing.as_deref())
                    && accept_share_proofs(shared, ready.share_proofs)
                    && accept_code_placement(placement, ready.code_placement.as_deref(), code)
                    && accept_code_scrub(scrub, ready.code_scrub_ms)
                    && accept_code_extent_ranges(width, ready.code_extent_ranges, code)
                    && accept_code_scrub_workers(
                        scrub,
                        batch,
                        lanes,
                        (ready.code_scrub_batch, ready.code_scrub_lanes),
                    )
                    && accept_switch(reflink, ready.reflink_repair)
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

    /// The serving child for CPU and memory accounting.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }
}
