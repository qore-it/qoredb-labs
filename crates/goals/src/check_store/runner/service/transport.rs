use super::{Result, Run, ensure, invalid};
use crate::bench_server::{
    process::{
        MirrorBinding, PackingBinding, ProofBinding, SHUTDOWN_TIMEOUT, Service, ServiceOptions,
        SocketDir,
    },
    protocol::{Connection, Maintenance, MirrorOptions, Partition, TIER_READ_AUTO, Tier},
};
use serde_json::Value;
use std::{path::Path, time::Instant};

mod bindings;
mod optin;
pub(in crate::check_store::runner::service) use bindings::{
    Bindings, FrameBinding, PackingHost, ProofHost,
};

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

    /// A service that routes sealed ranges as four coded groups; `compact`
    /// additionally enables the opt-in compact frame codec.
    pub fn coded(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        dir: &Path,
        policy: &Tier,
        compact: Option<&Partition>,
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
                code: true,
                partition: compact.cloned(),
                compact: compact.is_some(),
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
        mut bindings: Bindings,
    ) -> Result<Self> {
        let work = Path::new(&run.session.work);
        let sockets = SocketDir::create(work)?;
        let socket = sockets.socket("check")?;
        let remaining = run.timeout()?;
        let start = Instant::now();
        let end = start + remaining;
        let packing = bindings.packing.take();
        let proof = bindings.proofs.take();
        let tier = match &packing {
            Some((Some(dir), _)) => Some((
                dir.clone(),
                Tier {
                    interval_ms: 1,
                    paused: false,
                },
            )),
            Some((None, _)) => None,
            None => bindings.tier.clone(),
        };
        let options = ServiceOptions {
            max_clients: 12,
            serial: false,
            group_size,
            maintenance: bindings.maintenance,
            partition: bindings.partition,
            tier,
            tier_read: bindings.tier_read,
            tier_cache_bytes: bindings.tier_cache_bytes,
        };
        let child = if let Some((packing, shared)) = &proof {
            Service::start_proofs(
                run.binary,
                Path::new(root),
                &socket,
                options,
                ProofBinding {
                    route: "dir",
                    packing: packing.as_deref(),
                    shared: *shared,
                },
                &work.join(log),
                end,
            )?
        } else if let Some((dir, mode)) = &packing {
            let route = if dir.is_some() { "dir" } else { "local" };
            Service::start_packing(
                run.binary,
                Path::new(root),
                &socket,
                options,
                PackingBinding {
                    mode: mode.as_str(),
                    route,
                },
                &work.join(log),
                end,
            )?
        } else if bindings.code {
            ensure(
                bindings.mirror.is_none() && !bindings.pool,
                "a coding binding cannot be combined with a pool or a mirror",
            )?;
            Service::start_code(
                run.binary,
                Path::new(root),
                &socket,
                options,
                bindings.compact,
                &work.join(log),
                end,
            )?
        } else if bindings.compact {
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

mod peer;
