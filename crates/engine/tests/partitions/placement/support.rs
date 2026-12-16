//! Shared fixtures for the coded placement checks.
use crate::support::*;
use qoredb::service::{TierOptions, TierReadStatus};
use qoredb::{CodePlacement, TierReadMode};
use std::collections::BTreeMap;

/// Sealed width. Four small frames keep one range under the 64 KiB target.
pub(crate) const ROWS: usize = 4;
/// Four groups of two adjacent slots.
pub(crate) const SLOTS: usize = 8;
const GROUPS: usize = 4;

pub(crate) fn member(root: &Path, index: usize) -> PathBuf {
    root.join(format!("code/slot-{index}"))
}

/// The shared workload sealed by `positions` ordinary main commits.
pub(crate) fn sample(positions: usize) -> tempfile::TempDir {
    let temp = temp();
    let root = temp.path();
    seed(&root.join("db"), positions);
    slots(root);
    temp
}

/// Commit `positions` of a periodic history: one incompressible heavy range in
/// every eight, so a fixed cycle aliases it and least-loaded rows cannot.
pub(crate) fn skew(positions: usize) -> tempfile::TempDir {
    let temp = temp();
    let root = temp.path();
    let mut store = Store::create(root.join("db"), StoreOptions::default()).unwrap();
    let mut noise = 0x9e37_79b9_7f4a_7c15u64;
    for index in 0..positions {
        let mut body = String::new();
        let size = if index % 32 == 0 { 9_000 } else { 160 };
        for _ in 0..size {
            noise = noise
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            body.push(char::from(b'!' + (noise >> 33) as u8 % 90));
        }
        let receipt = store
            .commit(&request(
                &format!("w{index}"),
                put(&entity(index), &body, index as i64),
            ))
            .unwrap();
        assert_eq!(receipt.sequence, index as u64 + 1);
    }
    drop(store);
    slots(root);
    temp
}

pub(super) fn slots(root: &Path) {
    for index in 0..SLOTS {
        fs::create_dir_all(member(root, index)).unwrap();
    }
}

/// Take whole slot directories offline or bring them back.
pub(crate) fn move_members(root: &Path, mask: u8, hide: bool) {
    for index in 0..SLOTS {
        if mask & (1 << index) != 0 {
            let from = member(root, index);
            let to = root.join(format!("offline-{index}"));
            if hide {
                fs::rename(from, to).unwrap();
            } else {
                fs::rename(to, from).unwrap();
            }
        }
    }
}

/// Replace one slot directory with a fresh empty one, as an operator would.
pub(crate) fn replace_slot(root: &Path, slot: usize) -> PathBuf {
    let replaced = root.join(format!("replaced-{slot}"));
    fs::rename(member(root, slot), &replaced).unwrap();
    fs::create_dir_all(member(root, slot)).unwrap();
    replaced
}

/// Placement and read policy for one real service bind.
#[derive(Clone, Copy)]
pub(crate) struct Setup {
    /// `None` leaves the choice to the persisted policy, defaulting to digest.
    pub(crate) mode: Option<CodePlacement>,
    pub(crate) reads: TierReadMode,
    pub(crate) shared: bool,
    pub(crate) paused: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            mode: None,
            reads: TierReadMode::Whole,
            shared: false,
            paused: false,
        }
    }
}

impl Setup {
    pub(crate) fn of(mode: CodePlacement, reads: TierReadMode) -> Self {
        Self {
            mode: Some(mode),
            reads,
            ..Self::default()
        }
    }

    pub(crate) fn inherited(reads: TierReadMode) -> Self {
        Self {
            reads,
            ..Self::default()
        }
    }

    pub(crate) fn shared(mut self) -> Self {
        self.shared = true;
        self
    }

    pub(crate) fn paused(mut self) -> Self {
        self.paused = true;
        self
    }
}

/// Open the coded store offline, optionally requiring one placement policy.
pub(crate) fn open(root: &Path, mode: Option<CodePlacement>) -> qoredb::Result<Store> {
    let store = Store::open_code(root.join("db"), StoreOptions::default(), &root.join("code"))?;
    match mode {
        Some(mode) => store.with_code_placement(mode),
        None => Ok(store),
    }
}

/// Bind the ordinary service over the coded store.
pub(crate) fn serve(root: &Path, setup: Setup) -> io::Result<Running> {
    let socket = root.join("db.sock");
    let store = open(root, setup.mode)
        .unwrap()
        .with_tier_reads(setup.reads)
        .unwrap();
    let store = if setup.shared {
        store.with_shared_proofs().unwrap()
    } else {
        store
    };
    let server = Server::bind_with_tier(
        store,
        &socket,
        ServerOptions::default(),
        8,
        MaintenanceOptions::default(),
        (!setup.paused).then_some(PartitionOptions {
            rows: ROWS,
            hot_rows: 0,
            interval_ms: 1,
        }),
        TierOptions {
            interval_ms: 1,
            paused: setup.paused,
        },
    )?;
    Ok(Running::spawn(server, &socket))
}

pub(crate) fn ready(c: &mut Client, through: u64) {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = c.tier_code().unwrap();
        if state.external_through == through {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "coded sealing stalled at {} with head {}",
            state.external_through,
            state.head
        );
        thread::sleep(Duration::from_millis(4));
    }
}

pub(crate) fn proofs(c: &mut Client, external: u64, through: u64) -> TierReadStatus {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = c.tier_reads().unwrap();
        if state.info.external_through == external && state.info.through == through {
            return state;
        }
        assert!(Instant::now() < deadline, "frame proof build stalled");
        thread::sleep(Duration::from_millis(4));
    }
}

/// The subset of `code_placement` these checks reason about.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Placement {
    pub(crate) mode: CodePlacement,
    pub(crate) durable: bool,
    pub(crate) marker: u64,
    pub(crate) odd: u64,
    pub(crate) buckets: [u64; SLOTS],
    /// Sixteen slot patterns, present only for the masked placements.
    pub(crate) mask: Option<[u64; 16]>,
    pub(crate) slots: [u64; SLOTS],
    pub(crate) peak: u64,
    pub(crate) through: u64,
    pub(crate) ranges: u64,
    pub(crate) bytes: u64,
    pub(crate) head: u64,
    pub(crate) store: qoredb::StoreId,
}

pub(crate) fn status(source: qoredb::CodePlacementStatus) -> Placement {
    Placement {
        mode: source.mode,
        durable: source.durable,
        marker: source.marker_bytes,
        odd: source.odd_ranges,
        buckets: source.bucket_bytes,
        mask: source.mask_bytes,
        slots: source.slot_bytes,
        peak: source.peak_link_bytes,
        through: source.external_through,
        ranges: source.external_ranges,
        bytes: source.external_bytes,
        head: source.head,
        store: source.store_id,
    }
}

pub(crate) fn placement(c: &mut Client) -> Placement {
    status(c.code_placement().unwrap())
}

/// A sealed range and the slot it occupies in each group.
pub(crate) struct Piece {
    /// The object digest every piece of this range is filed under.
    pub(crate) name: String,
    /// Three bucket bits from groups 0, 1 and 2; group 3 carries their parity.
    pub(crate) row: usize,
    pub(crate) slots: [usize; GROUPS],
}

/// The real files under the eight slot directories.
pub(crate) struct Physical {
    pub(crate) pieces: Vec<Piece>,
    pub(crate) bytes: [u64; SLOTS],
    pub(crate) counts: [u64; SLOTS],
    pub(crate) total: u64,
    /// One half length per sealed range.
    pub(crate) half: u64,
    pub(crate) max: u64,
}

/// Object digest to `(slot, length)` rows as the filesystem actually holds them.
pub(crate) fn scan(root: &Path) -> BTreeMap<String, Vec<(usize, u64)>> {
    let mut map: BTreeMap<String, Vec<(usize, u64)>> = BTreeMap::new();
    for slot in 0..SLOTS {
        for entry in fs::read_dir(member(root, slot)).unwrap() {
            let entry = entry.unwrap();
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let Some(base) = name.strip_suffix(".q42").map(str::to_owned) else {
                continue;
            };
            assert_eq!(
                base.len(),
                64,
                "a coded piece is named by its object digest"
            );
            map.entry(base)
                .or_default()
                .push((slot, entry.metadata().unwrap().len()));
        }
    }
    map
}

/// Require a complete coded layout and describe where every piece really is.
pub(crate) fn physical(root: &Path) -> Physical {
    let mut layout = Physical {
        pieces: Vec::new(),
        bytes: [0; SLOTS],
        counts: [0; SLOTS],
        total: 0,
        half: 0,
        max: 0,
    };
    for (name, mut found) in scan(root) {
        assert_eq!(
            found.len(),
            GROUPS,
            "each sealed range keeps one coded piece per group: {name}"
        );
        found.sort();
        let mut slots = [0; GROUPS];
        let mut sizes = [0; GROUPS];
        let mut seen = [false; GROUPS];
        for (slot, len) in found {
            let group = slot / 2;
            assert!(!seen[group], "one coded piece per group: {name}");
            seen[group] = true;
            slots[group] = slot;
            sizes[group] = len;
            layout.bytes[slot] += len;
            layout.counts[slot] += 1;
            layout.total += len;
        }
        assert_eq!(
            sizes, [sizes[0]; GROUPS],
            "all four pieces are the same half length: {name}"
        );
        layout.half += sizes[0];
        layout.max = layout.max.max(sizes[0]);
        let row = (slots[0] % 2) | ((slots[1] % 2) << 1) | ((slots[2] % 2) << 2);
        layout.pieces.push(Piece { name, row, slots });
    }
    layout
}

impl Physical {
    /// Ranges per bucket row.
    pub(crate) fn rows(&self) -> [usize; SLOTS] {
        let mut rows = [0; SLOTS];
        for piece in &self.pieces {
            rows[piece.row] += 1;
        }
        rows
    }

    /// Group 3 takes the parity of the three slot bits.
    pub(crate) fn parity(&self) {
        for piece in &self.pieces {
            assert_eq!(
                piece.slots[3] % 2,
                (piece.row.count_ones() as usize) & 1,
                "group 3 takes the parity of the three row bits"
            );
        }
    }

    /// One full cycle of eight ranges balances every pair of groups.
    pub(crate) fn pairwise(&self) {
        self.parity();
        let expected = self.pieces.len() / GROUPS;
        for first in 0..GROUPS {
            for second in first + 1..GROUPS {
                let mut combos = [[0usize; 2]; 2];
                for piece in &self.pieces {
                    combos[piece.slots[first] % 2][piece.slots[second] % 2] += 1;
                }
                for combo in combos.iter().flatten() {
                    assert_eq!(
                        *combo, expected,
                        "groups {first},{second} see every slot combination equally"
                    );
                }
            }
        }
    }
}

/// One entity and its pinned latest version at a cut.
pub(crate) type VersionRow = (String, Option<(VersionId, Option<String>)>);

/// One feed transaction without the per-store identity, so matched seeds compare.
pub(crate) type EventRow = (String, Vec<(VersionId, Option<String>)>);

/// The shared workload's pinned answers, comparable across stores and modes.
#[derive(Debug, PartialEq)]
pub(crate) struct Answers {
    pub(crate) items: Vec<EventRow>,
    pub(crate) events: usize,
    pub(crate) versions: Vec<VersionRow>,
}

/// Charge every stored piece once and tie the reported totals to the real files.
pub(crate) fn accounted(p: &Placement, layout: &Physical) {
    assert_eq!(layout.pieces.len() as u64, p.ranges);
    assert_eq!(
        layout.counts.iter().sum::<u64>(),
        4 * p.ranges,
        "four pieces per sealed range"
    );
    let padding = layout.total - 2 * p.bytes;
    assert!(
        padding.is_multiple_of(2) && padding <= 2 * p.ranges,
        "every odd length adds one padding byte to each of four pieces"
    );
    match p.mode {
        CodePlacement::Digest => {
            assert_eq!(
                (p.buckets, p.slots, p.peak, p.odd),
                ([0; SLOTS], [0; SLOTS], 0, 0),
                "the digest control schedules and charges no rows"
            );
            assert_eq!(p.mask, None, "the digest control keeps no slot patterns");
        }
        CodePlacement::Cycle
        | CodePlacement::Balanced
        | CodePlacement::Online
        | CodePlacement::Window => {
            assert_eq!(
                padding,
                2 * p.odd,
                "odd_ranges counts the odd original objects"
            );
            assert_eq!(
                layout.bytes, p.slots,
                "slot_bytes reports the real per-slot files"
            );
            assert_eq!(
                4 * p.buckets.iter().sum::<u64>(),
                layout.total,
                "bucket rows account for every stored piece"
            );
            if let Some(loads) = p.mask {
                assert_eq!(
                    p.buckets,
                    std::array::from_fn(|i| loads[i] + loads[i + 8]),
                    "bucket rows fold the two group-3 patterns of one row"
                );
            } else {
                assert!(
                    matches!(p.mode, CodePlacement::Cycle | CodePlacement::Balanced),
                    "only the eight-row policies keep no slot patterns"
                );
            }
            assert!(
                layout.half / 4 <= p.peak && p.peak <= layout.half,
                "the worst directed link carries at least the even split and at most every piece: {} of {}",
                p.peak,
                layout.half
            );
        }
    }
}

pub(crate) fn answers(c: &mut Client, cut: &BranchCut) -> Answers {
    let page = c.feed(cut, 0, PageLimits::default()).unwrap();
    let audit = c.audit(cut, 0, PageLimits::default()).unwrap();
    let items = page
        .items
        .into_iter()
        .map(|transaction| {
            let events = transaction
                .events
                .into_iter()
                .map(|version| {
                    (
                        version.version.id,
                        version.version.operation.payload().map(str::to_owned),
                    )
                })
                .collect();
            (transaction.request_id, events)
        })
        .collect();
    let versions = (0..ENTITIES)
        .map(|index| {
            let key = entity(index);
            let found = point(c, cut, &key, Selector::Latest);
            (
                key,
                found.map(|version| {
                    (
                        version.version.id,
                        version.version.operation.payload().map(str::to_owned),
                    )
                }),
            )
        })
        .collect();
    Answers {
        items,
        events: audit.events,
        versions,
    }
}
