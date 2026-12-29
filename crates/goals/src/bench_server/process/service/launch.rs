//! The opt-in launch bindings and their delegating starters.
use super::*;
mod experiment;

/// A second protected copy of the externally routed prefix. The interval and
/// prefix cap are optional so the operator defaults stay observable.
pub struct MirrorBinding<'a> {
    pub dir: &'a Path,
    pub options: MirrorOptions,
}

/// The opt-in sealed-frame packing policy and the route the sealed prefix
/// already takes: `code`, `pool`, `dir` or `local`.
pub struct PackingBinding<'a> {
    pub mode: &'a str,
    pub route: &'a str,
}

/// A verified frame-proof binding: the externally routed prefix (`dir`, `code`
/// or `pool`), an optional sealing representation and whether one proof record
/// may serve both dependent frames of one lookup.
pub struct ProofBinding<'a> {
    pub route: &'a str,
    /// `None` keeps the plain un-compacted binding and needs no partition rows;
    /// `Some("off")` adds compact frames; another mode adds that packing too.
    pub packing: Option<&'a str>,
    pub shared: bool,
}

/// An opt-in coded placement policy over the four coded groups: the external
/// route is always `--tier-code`, `packing` selects the sealing representation
/// exactly as for [`ProofBinding`], and `shared` adds `--share-proofs`.
pub struct PlacementBinding<'a> {
    pub mode: &'a str,
    pub packing: Option<&'a str>,
    pub shared: bool,
}

/// A coded binding whose sealed ranges are grouped into immutable extents:
/// `width` is the optional ranges per extent, `mode` the optional placement
/// policy, `packing` selects the sealing representation (`Some` adds compact
/// frames plus that packing), `shared` adds `--share-proofs`, `scrub_ms` the
/// automatic scrub interval, and `batch`/`lanes` bound one scrub wakeup.
pub struct ExtentBinding<'a> {
    pub width: Option<usize>,
    pub mode: Option<&'a str>,
    pub packing: Option<&'a str>,
    pub shared: bool,
    pub scrub_ms: Option<u64>,
    pub batch: usize,
    pub lanes: usize,
    pub reflink: bool,
}

impl Service {
    pub fn start_local_cached(
        binary: &Path,
        store: &Path,
        socket: &Path,
        options: ServiceOptions,
        cache_bytes: usize,
        log: &Path,
        deadline: Instant,
    ) -> Result<Self, GoalError> {
        Self::start_with(
            binary,
            store,
            socket,
            options,
            CopyRoute::Local(Some(cache_bytes)),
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

    /// Start with the opt-in sealed-frame packing. `--compact-frames` is always
    /// passed, and `binding.route` selects `--tier-code`, `--tier-pool`,
    /// `--tier-dir` or no tier flag at all.
    pub fn start_packing(
        binary: &Path,
        store: &Path,
        socket: &Path,
        options: ServiceOptions,
        binding: PackingBinding<'_>,
        log: &Path,
        deadline: Instant,
    ) -> Result<Self, GoalError> {
        Self::start_with(
            binary,
            store,
            socket,
            options,
            CopyRoute::Packing {
                mode: binding.mode,
                route: binding.route,
            },
            log,
            deadline,
        )
    }

    /// Start with the verified frame-proof reads; `binding.route` selects
    /// `--tier-code`, `--tier-pool` or `--tier-dir`, `binding.packing` the
    /// optional representation, and `binding.shared` adds `--share-proofs`.
    pub fn start_proofs(
        binary: &Path,
        store: &Path,
        socket: &Path,
        options: ServiceOptions,
        binding: ProofBinding<'_>,
        log: &Path,
        deadline: Instant,
    ) -> Result<Self, GoalError> {
        Self::start_with(
            binary,
            store,
            socket,
            options,
            CopyRoute::Proofs {
                route: binding.route,
                packing: binding.packing,
                shared: binding.shared,
            },
            log,
            deadline,
        )
    }

    /// Start a coded binding with an explicit placement policy. The route is
    /// always `--tier-code`, `binding.packing` adds the optional sealing
    /// representation and `binding.shared` adds `--share-proofs`.
    pub fn start_placement(
        binary: &Path,
        store: &Path,
        socket: &Path,
        options: ServiceOptions,
        binding: PlacementBinding<'_>,
        log: &Path,
        deadline: Instant,
    ) -> Result<Self, GoalError> {
        Self::start_with(
            binary,
            store,
            socket,
            options,
            CopyRoute::Placement {
                mode: binding.mode,
                packing: binding.packing,
                shared: binding.shared,
            },
            log,
            deadline,
        )
    }

    /// Start a coded binding with the automatic scrub on `interval_ms`. The
    /// route is always `--tier-code` plus `--code-scrub-ms`; no sealing
    /// representation, placement or shared-proof flag is passed.
    pub fn start_scrub(
        binary: &Path,
        store: &Path,
        socket: &Path,
        options: ServiceOptions,
        interval_ms: u64,
        log: &Path,
        deadline: Instant,
    ) -> Result<Self, GoalError> {
        Self::start_with(
            binary,
            store,
            socket,
            options,
            CopyRoute::Scrub(interval_ms),
            log,
            deadline,
        )
    }

    /// Start a coded binding whose sealed ranges are grouped into immutable
    /// extents. The route is always `--tier-code`; `binding.packing` adds
    /// compact frames plus that packing policy, `binding.shared` adds
    /// `--share-proofs`, and the scrub, batch and lane counts add their own
    /// bounded flags.
    pub fn start_extents(
        binary: &Path,
        store: &Path,
        socket: &Path,
        options: ServiceOptions,
        binding: ExtentBinding<'_>,
        log: &Path,
        deadline: Instant,
    ) -> Result<Self, GoalError> {
        if binding.reflink && binding.scrub_ms.is_none() {
            return Err(GoalError::Invalid(
                "copy-on-write repair needs the automatic scrub".into(),
            ));
        }
        Self::start_with(
            binary,
            store,
            socket,
            options,
            CopyRoute::Extents {
                width: binding.width,
                placement: binding.mode,
                packing: binding.packing,
                shared: binding.shared,
                scrub: binding.scrub_ms,
                batch: binding.batch,
                lanes: binding.lanes,
                reflink: binding.reflink,
            },
            log,
            deadline,
        )
    }
}
