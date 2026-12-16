//! Seal-time placement plans: maximum-saving and demand-weighted packing.
//!
//! A plan decides which frames of one sealed range may reference one earlier
//! same-key put. Planned keeps the largest raw independent-versus-reference
//! saving; adaptive weights the same legal edges by recorded main-branch point
//! demand. Every installed record still decodes exactly, so these tests own
//! selection, demand accounting, the per-bind reset, coded snapshots and the
//! degraded bind. Codec, matching and injected-fault checks belong to the
//! engine tests.
use crate::packing::*;
use crate::support::*;
use qoredb::TierReadMode;
use qoredb::service::{FramePacking, PackingPlanStatus, TierOptions};

#[path = "planner/continuity.rs"]
mod continuity;
#[path = "planner/decisions.rs"]
mod decisions;
#[path = "planner/demand.rs"]
mod demand;
#[path = "planner/proofs.rs"]
mod proofs;

pub(crate) const KEY: &str = "plan/doc";
/// Sealed width. Three near copies keep one predecessor chain in one range.
pub(crate) const WIDTH: usize = 3;
/// High-entropy payload length of every near copy.
pub(crate) const LEN: usize = 8180;
/// Main point reads of the middle version before the first range seals.
pub(crate) const HITS: usize = 16;

/// The same text with its last `span` bytes replaced.
pub(crate) fn tail_edited(base: &str, seed: u64, span: usize) -> String {
    let mut bytes = base.as_bytes().to_vec();
    let at = bytes.len() - span;
    bytes[at..].copy_from_slice(noise(seed, span).as_bytes());
    String::from_utf8(bytes).unwrap()
}

/// Three high-entropy near copies: the first edit touches 16 tail bytes, the
/// second 120, so the larger raw saving is the first link of the chain.
pub(crate) fn versions() -> Vec<String> {
    let base = format!("plantoken {}", noise(301, LEN));
    vec![
        base.clone(),
        tail_edited(&base, 302, 16),
        tail_edited(&base, 303, 120),
    ]
}

pub(crate) struct Seeded {
    pub(crate) dir: tempfile::TempDir,
    pub(crate) db: PathBuf,
    pub(crate) objects: PathBuf,
    pub(crate) socket: PathBuf,
}

impl Seeded {
    pub(crate) fn live(&self, mode: FramePacking, reads: TierReadMode) -> Running {
        serve_plan(
            &self.db,
            &self.objects,
            &self.socket,
            mode,
            WIDTH,
            WIDTH as u64,
            reads,
        )
    }
}

/// Serve one store together with the client that reads it.
pub(crate) struct Live {
    pub(crate) server: Running,
    pub(crate) client: Client,
}

/// Seed one closed store with the given versions of the plan key.
pub(crate) fn seeded(payloads: &[String]) -> Seeded {
    let writes: Vec<(String, String)> = payloads
        .iter()
        .map(|payload| (KEY.to_owned(), payload.clone()))
        .collect();
    seeded_writes(&writes)
}

/// Seed one closed store with explicit key/payload writes at positions 1..n.
pub(crate) fn seeded_writes(writes: &[(String, String)]) -> Seeded {
    let dir = temp();
    let db = dir.path().join("db");
    let objects = dir.path().join("objects");
    let socket = dir.path().join("db.sock");
    fs::create_dir(&objects).unwrap();
    {
        let mut store = Store::create(&db, StoreOptions::default()).unwrap();
        for (i, (key, payload)) in writes.iter().enumerate() {
            write_store(&mut store, key, payload, i as i64 + 1);
        }
    }
    Seeded {
        dir,
        db,
        objects,
        socket,
    }
}

/// How one planned range is served: width, protected tail, reads and proofs.
#[derive(Clone, Copy)]
pub(crate) struct Serve {
    pub(crate) rows: usize,
    pub(crate) hot_rows: u64,
    pub(crate) reads: TierReadMode,
    pub(crate) shared: bool,
}

/// A bound store with the requested reads and optional shared proof lookups.
fn bound(db: &Path, objects: &Path, reads: TierReadMode, shared: bool) -> Store {
    let store = Store::open_bound(db, StoreOptions::default(), Some(objects))
        .unwrap()
        .with_tier_reads(reads)
        .unwrap();
    if shared {
        store.with_shared_proofs().unwrap()
    } else {
        store
    }
}

/// Serve a freshly bound store with compact sealing and these options.
pub(crate) fn serve_with(
    db: &Path,
    objects: &Path,
    socket: &Path,
    mode: FramePacking,
    options: Serve,
) -> Running {
    let store = bound(db, objects, options.reads, options.shared);
    let server = Server::bind_with_tier(
        store,
        socket,
        ServerOptions::default(),
        8,
        MaintenanceOptions::default(),
        Some(PartitionOptions {
            rows: options.rows,
            hot_rows: options.hot_rows,
            interval_ms: 1,
        }),
        TierOptions {
            interval_ms: 1,
            paused: false,
        },
    )
    .unwrap()
    .with_compact_sealing()
    .unwrap()
    .with_frame_packing(mode)
    .unwrap();
    Running::spawn(server, socket)
}

/// Serve a planned range with separate proof lookups.
pub(crate) fn serve_plan(
    db: &Path,
    objects: &Path,
    socket: &Path,
    mode: FramePacking,
    rows: usize,
    hot_rows: u64,
    reads: TierReadMode,
) -> Running {
    serve_with(
        db,
        objects,
        socket,
        mode,
        Serve {
            rows,
            hot_rows,
            reads,
            shared: false,
        },
    )
}

/// Rebind an existing store with these options and paused tier work.
pub(crate) fn rebind_with(seed: &Seeded, mode: FramePacking, options: Serve) -> Running {
    let store = bound(&seed.db, &seed.objects, options.reads, options.shared);
    let server = Server::bind_with_tier(
        store,
        &seed.socket,
        ServerOptions::default(),
        8,
        MaintenanceOptions::default(),
        Some(PartitionOptions {
            rows: options.rows,
            hot_rows: options.hot_rows,
            interval_ms: 1,
        }),
        TierOptions {
            interval_ms: 1,
            paused: true,
        },
    )
    .unwrap()
    .with_compact_sealing()
    .unwrap()
    .with_frame_packing(mode)
    .unwrap();
    Running::spawn(server, &seed.socket)
}

/// Rebind an existing store with paused tier work and separate proofs.
pub(crate) fn rebind(seed: &Seeded, mode: FramePacking, reads: TierReadMode) -> Running {
    rebind_with(
        seed,
        mode,
        Serve {
            rows: WIDTH,
            hot_rows: 1_000_000,
            reads,
            shared: false,
        },
    )
}

/// Read the middle version `times` times on the main branch.
pub(crate) fn hit_middle(c: &mut Client, times: usize) {
    let cut = c.pin("main", None).unwrap();
    let id = VersionId {
        transaction: 2,
        ordinal: 0,
    };
    for _ in 0..times {
        let hit = point(c, &cut, KEY, Selector::Exact(id)).expect("middle version");
        assert_eq!(hit.version.id, id);
    }
}

/// Three later writes to other keys force the three seeded positions to seal.
pub(crate) fn later(c: &mut Client, from: usize) {
    for i in from..from + WIDTH {
        write(
            c,
            &format!("later{i}"),
            &format!("plan/later/{i}"),
            &noise(400 + i as u64, 512),
            50 + i as i64,
        );
    }
}

/// Serve the fixture, read the middle `HITS` times, then seal one range.
pub(crate) fn sealed(seed: &Seeded, mode: FramePacking, reads: TierReadMode) -> Live {
    let server = seed.live(mode, reads);
    let mut client = server.client();
    hit_middle(&mut client, HITS);
    later(&mut client, 0);
    wait_through(&mut client, WIDTH as u64);
    if reads == TierReadMode::Frame {
        wait_proofs(&mut client, WIDTH as u64);
    }
    Live { server, client }
}

pub(crate) fn wait_through(c: &mut Client, through: u64) {
    wait_for(
        "sealed range",
        || c.packing().unwrap(),
        |s| s.through == through,
    );
}

pub(crate) fn wait_proofs(c: &mut Client, through: u64) {
    wait_for(
        "frame proofs",
        || c.tier_reads().unwrap(),
        |s| s.info.through == through && s.info.external_through == through && !s.pending,
    );
}

/// Physical frames one proven point read fetches for a sealed version.
pub(crate) fn frames_for(c: &mut Client, transaction: u64) -> u64 {
    let cut = c.pin("main", None).unwrap();
    let before = c.tier_reads().unwrap().frame_reads;
    let id = VersionId {
        transaction,
        ordinal: 0,
    };
    let version = point(c, &cut, KEY, Selector::Exact(id)).expect("sealed version");
    assert_eq!(version.version.id, id);
    assert!(version.version.operation.payload().is_some());
    c.tier_reads().unwrap().frame_reads - before
}

/// Demand observations, resident entries and evicted observations since bind.
pub(crate) fn counts(c: &mut Client) -> (u64, u64, u64) {
    let plan = c.packing_plan().unwrap();
    (plan.observations, plan.resident, plan.evicted)
}

/// Plan counters are zero unless planned or adaptive packing is enabled.
pub(crate) fn assert_plan_zero(plan: &PackingPlanStatus) {
    assert_eq!((plan.capacity, plan.observations), (0, 0));
    assert_eq!((plan.resident, plan.evicted), (0, 0));
    assert_eq!((plan.batches, plan.transactions), (0, 0));
    assert_eq!((plan.candidates, plan.selected), (0, 0));
    assert_eq!((plan.candidate_reads, plan.selected_reads), (0, 0));
    assert_eq!(
        (plan.independent_bytes, plan.output_bytes, plan.saved_bytes),
        (0, 0, 0)
    );
    assert_eq!((plan.greedy_saved_bytes, plan.optimal_saved_bytes), (0, 0));
    assert_eq!(
        (plan.read_cost_bytes, plan.penalty_units, plan.score_units),
        (0, 0, 0)
    );
}

/// Byte copy of a closed store: identity and frame contents are preserved.
pub(crate) fn clone_store(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        assert!(
            entry.file_type().unwrap().is_file(),
            "unexpected store entry"
        );
        fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
    }
}

/// One coded slot directory of the four-group layout.
pub(crate) fn member(root: &Path, index: usize) -> PathBuf {
    root.join("code").join(format!("slot-{index}"))
}

/// Hide or restore the two slots that carry one coded group.
pub(crate) fn hide_pair(root: &Path, pair: usize, hide: bool) {
    for index in 2 * pair..2 * pair + 2 {
        let from = member(root, index);
        let to = root.join(format!("offline-{index}"));
        if hide {
            fs::rename(from, to).unwrap();
        } else {
            fs::rename(to, from).unwrap();
        }
    }
}

/// Seed one closed coded store with the given versions of the plan key.
pub(crate) fn coded(payloads: &[String]) -> tempfile::TempDir {
    let dir = temp();
    {
        let mut store = Store::create(dir.path().join("db"), StoreOptions::default()).unwrap();
        for (i, payload) in payloads.iter().enumerate() {
            write_store(&mut store, KEY, payload, i as i64 + 1);
        }
    }
    for index in 0..8 {
        fs::create_dir_all(member(dir.path(), index)).unwrap();
    }
    dir
}

/// Serve the coded slots with the requested packing and sparse read policy.
pub(crate) fn serve_code(
    root: &Path,
    mode: FramePacking,
    paused: bool,
    reads: TierReadMode,
) -> io::Result<Running> {
    serve_coded(root, mode, paused, reads, false)
}

/// Serve the coded slots, optionally sharing one proof per lookup.
pub(crate) fn serve_coded(
    root: &Path,
    mode: FramePacking,
    paused: bool,
    reads: TierReadMode,
    shared: bool,
) -> io::Result<Running> {
    let socket = root.join("db.sock");
    let mut store = Store::open_without_full_repair_code(
        root.join("db"),
        StoreOptions::default(),
        &root.join("code"),
    )
    .unwrap()
    .with_tier_reads(reads)
    .unwrap();
    if shared {
        store = store.with_shared_proofs().unwrap();
    }
    let partition = (!paused).then_some(PartitionOptions {
        rows: WIDTH,
        hot_rows: WIDTH as u64,
        interval_ms: 1,
    });
    let server = Server::bind_with_tier(
        store,
        &socket,
        ServerOptions::default(),
        8,
        MaintenanceOptions::default(),
        partition,
        TierOptions {
            interval_ms: 1,
            paused,
        },
    )?;
    let server = if paused {
        server
    } else {
        server.with_compact_sealing()?.with_frame_packing(mode)?
    };
    Ok(Running::spawn(server, &socket))
}

/// Wait for coded coverage of the sealed prefix.
pub(crate) fn wait_code(c: &mut Client, through: u64) {
    wait_for(
        "coded coverage",
        || c.tier_code().unwrap(),
        |s| s.external_through == through,
    );
}
