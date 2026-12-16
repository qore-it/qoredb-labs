//! The single launch path every optional binding funnels through.
use super::*;

impl Host {
    pub(super) fn launch(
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
        } else if let Some(mode) = bindings.placement.take() {
            ensure(bindings.code, "a placement policy requires the coded route")?;
            ensure(
                bindings.mirror.is_none() && !bindings.pool,
                "a coded placement cannot be combined with a pool or a mirror",
            )?;
            Service::start_placement(
                run.binary,
                Path::new(root),
                &socket,
                options,
                PlacementBinding {
                    mode: &mode,
                    packing: None,
                    shared: false,
                },
                &work.join(log),
                end,
            )?
        } else if let Some(extents) = bindings.extents.take() {
            ensure(bindings.code, "grouped extents require the coded route")?;
            ensure(
                bindings.mirror.is_none() && !bindings.pool,
                "grouped extents cannot be combined with a pool or a mirror",
            )?;
            ensure(
                bindings.placement.is_none() && bindings.scrub.is_none(),
                "grouped extents own their placement and scrub flags",
            )?;
            let binding = ExtentBinding {
                width: extents.width,
                mode: extents.mode.as_deref(),
                packing: None,
                shared: false,
                scrub_ms: extents.scrub,
                batch: extents.batch,
                lanes: extents.lanes,
                reflink: extents.reflink,
            };
            Service::start_extents(
                run.binary,
                Path::new(root),
                &socket,
                options,
                binding,
                &work.join(log),
                end,
            )?
        } else if let Some(interval_ms) = bindings.scrub {
            ensure(
                bindings.mirror.is_none() && !bindings.pool && !bindings.compact,
                "a coded scrub cannot be combined with a pool, a mirror or compact frames",
            )?;
            ensure(bindings.code, "a coded scrub requires the coded route")?;
            Service::start_scrub(
                run.binary,
                Path::new(root),
                &socket,
                options,
                interval_ms,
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
}
