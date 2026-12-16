//! The bound service handle: starting, connecting, stopping and killing.
use super::*;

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

    /// A coded binding with the automatic scrub at `interval_ms`.
    pub fn scrubbed(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        dir: &Path,
        policy: &Tier,
        interval_ms: u64,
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
                scrub: Some(interval_ms),
                ..Bindings::default()
            },
        )
    }

    /// A coded binding whose sealed ranges are grouped into immutable extents,
    /// with the optional placement policy and the bounded automatic scrub.
    pub fn grouped_extents(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        dir: &Path,
        launch: ExtentLaunch<'_>,
        log: &str,
    ) -> Result<Self> {
        Self::launch(
            run,
            root,
            1,
            log,
            id,
            Bindings {
                tier: Some((dir.to_path_buf(), *launch.policy)),
                code: true,
                extents: Some(launch.spec()),
                ..Bindings::default()
            },
        )
    }

    /// A coded binding with an explicit placement policy; `mode` of `None`
    /// keeps the stored policy and needs no placement flag at all.
    pub fn placed(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        dir: &Path,
        launch: PlacementLaunch<'_>,
        log: &str,
    ) -> Result<Self> {
        Self::launch(
            run,
            root,
            1,
            log,
            id,
            Bindings {
                tier: Some((dir.to_path_buf(), *launch.policy)),
                code: true,
                partition: launch.seal.cloned(),
                placement: launch.mode.map(str::to_owned),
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
