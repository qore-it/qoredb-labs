use super::{Result, Run, ensure, invalid};
use crate::bench_server::{
    process::{MirrorBinding, SHUTDOWN_TIMEOUT, Service, ServiceOptions, SocketDir},
    protocol::{Connection, Maintenance, MirrorOptions, Partition, TIER_READ_AUTO, Tier},
};
use serde_json::Value;
use std::{path::Path, path::PathBuf, time::Instant};

#[derive(Default)]
pub(super) struct Bindings {
    maintenance: Option<Maintenance>,
    partition: Option<Partition>,
    tier: Option<(PathBuf, Tier)>,
    tier_read: Option<String>,
    tier_cache_bytes: Option<usize>,
    mirror: Option<(PathBuf, MirrorOptions)>,
    pool: bool,
    compact: bool,
}

/// One external tier directory, movement policy and verified read mode.
pub(super) struct FrameBinding<'a> {
    pub dir: &'a Path,
    pub policy: Tier,
    pub mode: &'a str,
}

impl FrameBinding<'_> {
    pub(super) fn bindings(&self) -> Bindings {
        Bindings {
            tier: Some((self.dir.to_path_buf(), self.policy)),
            tier_read: Some(self.mode.to_owned()),
            ..Bindings::default()
        }
    }
}

pub(super) struct Host {
    child: Service,
    _sockets: SocketDir,
    start: Instant,
    end: Instant,
}

impl Host {
    pub fn start(run: &Run<'_>, root: &str) -> Result<Self> {
        Self::launch(run, root, 1, "serve.log", run.store_id, Bindings::default())
    }

    pub fn grouped(run: &Run<'_>, root: &str) -> Result<Self> {
        Self::launch(
            run,
            root,
            8,
            "grouped.log",
            run.store_id,
            Bindings::default(),
        )
    }

    pub fn managed(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        policy: &Maintenance,
        log: &str,
    ) -> Result<Self> {
        Self::launch(
            run,
            root,
            8,
            log,
            id,
            Bindings {
                maintenance: Some(policy.clone()),
                ..Bindings::default()
            },
        )
    }

    /// Ordinary service on an arbitrary store; no tuning flags.
    pub fn plain(run: &Run<'_>, root: &str, id: [u8; 16], log: &str) -> Result<Self> {
        Self::launch(run, root, 1, log, id, Bindings::default())
    }

    pub fn partitioned(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        policy: &Partition,
        log: &str,
    ) -> Result<Self> {
        Self::launch(
            run,
            root,
            1,
            log,
            id,
            Bindings {
                partition: Some(policy.clone()),
                ..Bindings::default()
            },
        )
    }

    /// A service that moves existing sealed ranges into an external directory.
    pub fn tiered(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        dir: &Path,
        policy: &Tier,
        log: &str,
    ) -> Result<Self> {
        Self::launch(
            run,
            root,
            1,
            log,
            id,
            Bindings {
                tier: Some((dir.to_path_buf(), *policy)),
                ..Bindings::default()
            },
        )
    }

    /// A service that routes sealed ranges into a caller-provisioned pool.
    pub fn pooled(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        dir: &Path,
        policy: &Tier,
        log: &str,
    ) -> Result<Self> {
        Self::launch(
            run,
            root,
            1,
            log,
            id,
            Bindings {
                tier: Some((dir.to_path_buf(), *policy)),
                pool: true,
                ..Bindings::default()
            },
        )
    }

    /// A tiered service with an explicit verified frame-proof read mode.
    pub fn tiered_read(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        binding: FrameBinding<'_>,
        log: &str,
    ) -> Result<Self> {
        Self::launch(run, root, 1, log, id, binding.bindings())
    }

    /// A tiered service in the demand-driven transient proof-cache mode.
    pub fn tiered_cache(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        dir: &Path,
        policy: Tier,
        cache_bytes: Option<usize>,
        log: &str,
    ) -> Result<Self> {
        Self::launch(
            run,
            root,
            1,
            log,
            id,
            Bindings {
                tier: Some((dir.to_path_buf(), policy)),
                tier_read: Some(TIER_READ_AUTO.into()),
                tier_cache_bytes: cache_bytes,
                ..Bindings::default()
            },
        )
    }

    /// A tiered service that also protects the routed prefix in a second directory.
    pub fn mirrored(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        dir: &Path,
        policy: Tier,
        mirror: MirrorBinding<'_>,
        log: &str,
    ) -> Result<Self> {
        Self::launch(
            run,
            root,
            1,
            log,
            id,
            Bindings {
                tier: Some((dir.to_path_buf(), policy)),
                mirror: Some((mirror.dir.to_path_buf(), mirror.options)),
                ..Bindings::default()
            },
        )
    }

    /// A mirrored binding with an explicit verified frame-proof read mode.
    pub fn mirrored_read(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        binding: FrameBinding<'_>,
        mirror: &Path,
        options: MirrorOptions,
        log: &str,
    ) -> Result<Self> {
        let mut bindings = binding.bindings();
        bindings.mirror = Some((mirror.to_path_buf(), options));
        Self::launch(run, root, 8, log, id, bindings)
    }

    /// Sealing plus external placement with an explicit frame-proof read mode.
    pub fn sealed_tiered_read(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        seal: &Partition,
        binding: FrameBinding<'_>,
        log: &str,
    ) -> Result<Self> {
        Self::launch(
            run,
            root,
            1,
            log,
            id,
            Bindings {
                partition: Some(seal.clone()),
                ..binding.bindings()
            },
        )
    }

    pub fn compacting(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        policy: &Partition,
        log: &str,
    ) -> Result<Self> {
        Self::launch(
            run,
            root,
            1,
            log,
            id,
            Bindings {
                partition: Some(policy.clone()),
                compact: true,
                ..Bindings::default()
            },
        )
    }

    fn launch(
        run: &Run<'_>,
        root: &str,
        group_size: usize,
        log: &str,
        id: [u8; 16],
        bindings: Bindings,
    ) -> Result<Self> {
        let work = Path::new(&run.session.work);
        let sockets = SocketDir::create(work)?;
        let socket = sockets.socket("check")?;
        let remaining = run.timeout()?;
        let start = Instant::now();
        let end = start + remaining;
        let options = ServiceOptions {
            max_clients: 12,
            serial: false,
            group_size,
            maintenance: bindings.maintenance,
            partition: bindings.partition,
            tier: bindings.tier,
            tier_read: bindings.tier_read,
            tier_cache_bytes: bindings.tier_cache_bytes,
        };
        let child = if bindings.compact {
            Service::start_compacting(
                run.binary,
                Path::new(root),
                &socket,
                options,
                bindings.pool,
                &work.join(log),
                end,
            )?
        } else if bindings.pool {
            ensure(
                bindings.mirror.is_none(),
                "a mirror directory cannot be combined with a pool",
            )?;
            Service::start_pool(
                run.binary,
                Path::new(root),
                &socket,
                options,
                &work.join(log),
                end,
            )?
        } else {
            match bindings.mirror {
                Some((dir, mirror)) => Service::start_mirrored(
                    run.binary,
                    Path::new(root),
                    &socket,
                    options,
                    MirrorBinding {
                        dir: &dir,
                        options: mirror,
                    },
                    &work.join(log),
                    end,
                )?,
                None => Service::start(
                    run.binary,
                    Path::new(root),
                    &socket,
                    options,
                    &work.join(log),
                    end,
                )?,
            }
        };
        ensure(
            child.ready().store_id.0 == id,
            "service opened the wrong store",
        )?;
        Ok(Self {
            child,
            _sockets: sockets,
            start,
            end,
        })
    }

    pub fn connect(&self) -> Result<Peer> {
        let connection = Connection::connect(self.child.socket(), self.end)?;
        Ok(Peer {
            connection,
            end: self.end,
        })
    }

    pub fn ready(&self) -> &crate::bench_server::protocol::ReadyLine {
        self.child.ready()
    }

    pub fn finish(self, run: &mut Run<'_>) -> Result<()> {
        let started = self.start;
        let result = self.stop();
        run.session
            .meter
            .record(started.elapsed().as_millis() as u64);
        result
    }

    pub fn stop(mut self) -> Result<()> {
        ensure(
            self.connect()?.rpc(serde_json::json!({"op":"shutdown"}))? == true,
            "shutdown was not accepted",
        )?;
        let time = self
            .end
            .saturating_duration_since(Instant::now())
            .min(SHUTDOWN_TIMEOUT);
        let status = self
            .child
            .await_exit(time)?
            .ok_or_else(|| invalid("server shutdown timed out"))?;
        ensure(
            status.success() && !self.child.socket().exists(),
            "server failed to release store and socket",
        )
    }

    pub fn kill(mut self) -> Result<()> {
        ensure(self.child.kill()?, "writer was not alive at crash boundary")
    }

    pub fn kill_counted(self, run: &mut Run<'_>) -> Result<()> {
        let started = self.start;
        let result = self.kill();
        run.session
            .meter
            .record(started.elapsed().as_millis() as u64);
        result
    }

    pub fn expect_fenced(mut self, run: &mut Run<'_>) -> Result<()> {
        let timeout = self
            .end
            .saturating_duration_since(Instant::now())
            .min(SHUTDOWN_TIMEOUT);
        let status = self.child.await_exit(timeout)?;
        run.session
            .meter
            .record(self.start.elapsed().as_millis() as u64);
        ensure(
            status.is_some_and(|s| s.code() == Some(1)) && !self.child.socket().exists(),
            "corrupt service did not exit with the recovery fence",
        )
    }
}

pub(super) struct Peer {
    connection: Connection,
    end: Instant,
}

impl Peer {
    pub fn rpc(&mut self, request: Value) -> Result<Value> {
        ensure(Instant::now() < self.end, "service deadline exceeded")?;
        let op = request
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("request")
            .to_string();
        self.connection
            .call(request)
            .map_err(|error| invalid(&format!("{op}: {error}")))
    }

    pub fn tier(&mut self) -> Result<Value> {
        ensure(Instant::now() < self.end, "service deadline exceeded")?;
        self.connection
            .tier()
            .map_err(|error| invalid(&format!("tier: {error}")))
    }

    pub fn tier_reads(&mut self) -> Result<Value> {
        ensure(Instant::now() < self.end, "service deadline exceeded")?;
        self.connection
            .tier_reads()
            .map_err(|error| invalid(&format!("tier_reads: {error}")))
    }

    pub fn tier_cache(&mut self) -> Result<Value> {
        ensure(Instant::now() < self.end, "service deadline exceeded")?;
        self.connection
            .tier_cache()
            .map_err(|error| invalid(&format!("tier_cache: {error}")))
    }

    pub fn tier_mirror(&mut self) -> Result<Value> {
        ensure(Instant::now() < self.end, "service deadline exceeded")?;
        self.connection
            .tier_mirror()
            .map_err(|error| invalid(&format!("tier_mirror: {error}")))
    }

    pub fn tier_pool(&mut self) -> Result<Value> {
        ensure(Instant::now() < self.end, "service deadline exceeded")?;
        self.connection
            .tier_pool()
            .map_err(|error| invalid(&format!("tier_pool: {error}")))
    }

    pub fn compaction(&mut self) -> Result<Value> {
        ensure(Instant::now() < self.end, "service deadline exceeded")?;
        self.connection
            .compaction()
            .map_err(|error| invalid(&format!("compaction: {error}")))
    }
}
