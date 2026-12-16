//! Fixtures for opt-in online and rolling-window placement on a real service.
use crate::placement::support::{
    Piece, Placement, ROWS, accounted, member, open, physical, ready, scan, slots,
};
use crate::support::*;
use qoredb::service::TierOptions;
use qoredb::{CodePlacement, TierReadMode};
use std::collections::BTreeMap;

/// Geometry of one real service bind for the masked placements.
#[derive(Clone, Copy)]
pub(crate) struct Open {
    pub(crate) mode: Option<CodePlacement>,
    pub(crate) reads: TierReadMode,
    pub(crate) shared: bool,
    pub(crate) partition: bool,
    pub(crate) paused: bool,
    pub(crate) interval_ms: u64,
}

impl Default for Open {
    fn default() -> Self {
        Self {
            mode: None,
            reads: TierReadMode::Whole,
            shared: false,
            partition: true,
            paused: false,
            interval_ms: 1,
        }
    }
}

impl Open {
    pub(crate) fn of(mode: CodePlacement) -> Self {
        Self {
            mode: Some(mode),
            ..Self::default()
        }
    }

    pub(crate) fn inherited() -> Self {
        Self::default()
    }

    /// Seal local ranges but transfer none of them.
    pub(crate) fn seal_only(mut self) -> Self {
        self.paused = true;
        self
    }

    /// No sealer at all: a bind that only serves.
    pub(crate) fn stopped(mut self) -> Self {
        self.partition = false;
        self.paused = true;
        self
    }

    pub(crate) fn throttle(mut self, interval_ms: u64) -> Self {
        self.interval_ms = interval_ms;
        self
    }

    pub(crate) fn reads(mut self, reads: TierReadMode) -> Self {
        self.reads = reads;
        self
    }

    pub(crate) fn shared(mut self) -> Self {
        self.shared = true;
        self
    }
}

pub(crate) fn bind(root: &Path, plan: Open) -> io::Result<Running> {
    let socket = root.join("db.sock");
    let store = open(root, plan.mode)
        .unwrap()
        .with_tier_reads(plan.reads)
        .unwrap();
    let store = if plan.shared {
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
        plan.partition.then_some(PartitionOptions {
            rows: ROWS,
            hot_rows: 0,
            interval_ms: 1,
        }),
        TierOptions {
            interval_ms: plan.interval_ms,
            paused: plan.paused,
        },
    )?;
    Ok(Running::spawn(server, &socket))
}

/// A private copy of the same closed seed, so every scenario plans the same ranges.
pub(crate) fn copy(root: &Path) -> tempfile::TempDir {
    let dir = temp();
    fs::create_dir(dir.path().join("db")).unwrap();
    for entry in fs::read_dir(root.join("db")).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), dir.path().join("db").join(entry.file_name())).unwrap();
    }
    slots(dir.path());
    dir
}

/// Leave every committed position in a sealed local range with no placement.
pub(crate) fn seal_backlog(root: &Path, positions: usize) -> u64 {
    let mut server = bind(root, Open::inherited().seal_only()).unwrap();
    let mut c = server.client();
    wait_settled(&mut c, positions as u64, WAIT);
    let status = c.partitions().unwrap();
    let ranges = status.info.partitions;
    assert_eq!(
        (status.info.through, ranges),
        (positions as u64, (positions / ROWS) as u64)
    );
    server.stop();
    ranges
}

/// Install at least `ranges` coded ranges and report how many the prefix holds.
pub(crate) fn wait_ranges(c: &mut Client, ranges: u64) -> u64 {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = c.tier_code().unwrap();
        if state.external_ranges >= ranges {
            return state.external_ranges;
        }
        assert!(
            Instant::now() < deadline,
            "coded sealing stalled at {} ranges",
            state.external_ranges
        );
        thread::sleep(Duration::from_millis(2));
    }
}

/// One position of the ramp seed: an incompressible body that grows per range.
pub(crate) fn ramp_put(index: usize) -> Mutation {
    let mut noise = 0x9e37_79b9_7f4a_7c15u64 ^ index as u64;
    let mut body = String::new();
    for _ in 0..700 + 700 * (index / ROWS) {
        noise = noise
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        body.push(char::from(b'!' + (noise >> 33) as u8 % 90));
    }
    put(&entity(index), &body, index as i64)
}

/// A closed seed whose sealed ranges grow strictly in length, so the rolling
/// size hints can be read in order against the real objects.
pub(crate) fn ramp(positions: usize) -> tempfile::TempDir {
    let temp = temp();
    let root = temp.path();
    let mut store = Store::create(root.join("db"), StoreOptions::default()).unwrap();
    for index in 0..positions {
        let receipt = store
            .commit(&request(&format!("w{index}"), ramp_put(index)))
            .unwrap();
        assert_eq!(receipt.sequence, index as u64 + 1);
    }
    drop(store);
    slots(root);
    temp
}

/// The original object length of every sealed range, measured by sealing the
/// same closed seed into one plain directory tier file per range.
pub(crate) struct Sizes {
    lengths: BTreeMap<String, u64>,
}

impl Sizes {
    pub(crate) fn len(&self) -> usize {
        self.lengths.len()
    }

    /// Ranges in seal order. The ramp seed's ranges grow strictly in length.
    pub(crate) fn rising(&self) -> Vec<(String, u64)> {
        let mut rows: Vec<(String, u64)> = self
            .lengths
            .iter()
            .map(|(name, len)| (name.clone(), *len))
            .collect();
        rows.sort_by_key(|(_, len)| *len);
        for pair in rows.windows(2) {
            assert!(
                pair[0].1 < pair[1].1,
                "the ramp seed must seal strictly longer ranges"
            );
        }
        rows
    }

    pub(crate) fn length(&self, name: &str) -> u64 {
        *self
            .lengths
            .get(name)
            .expect("one control object per sealed range")
    }

    /// Count of odd original objects, the placement marker's padding total.
    pub(crate) fn odd(&self) -> u64 {
        self.lengths.values().filter(|len| *len % 2 == 1).count() as u64
    }

    /// Tie every coded piece on disk to one half of its original object.
    pub(crate) fn check(&self, root: &Path) {
        let found = scan(root);
        assert_eq!(
            found.len(),
            self.lengths.len(),
            "one coded object per sealed range"
        );
        for (name, rows) in &found {
            let original = self.length(name);
            assert_eq!(rows.len(), 4, "four group pieces for {name}");
            for (slot, len) in rows {
                assert_eq!(
                    *len,
                    original.div_ceil(2),
                    "slot {slot} holds one half of the {original}-byte range"
                );
            }
        }
    }
}

pub(crate) fn lengths(source: &Path, positions: usize) -> Sizes {
    let dir = copy(source);
    let root = dir.path();
    fs::create_dir(root.join("tier")).unwrap();
    let store = Store::open_bound(
        root.join("db"),
        StoreOptions::default(),
        Some(&root.join("tier")),
    )
    .unwrap();
    let socket = root.join("tier.sock");
    let server = Server::bind_with_tier(
        store,
        &socket,
        ServerOptions::default(),
        8,
        MaintenanceOptions::default(),
        Some(PartitionOptions {
            rows: ROWS,
            hot_rows: 0,
            interval_ms: 1,
        }),
        TierOptions {
            interval_ms: 1,
            paused: false,
        },
    )
    .unwrap();
    let mut running = Running::spawn(server, &socket);
    let mut c = running.client();
    ready(&mut c, positions as u64);
    running.stop();
    let mut measured = BTreeMap::new();
    for entry in fs::read_dir(root.join("tier")).unwrap() {
        let entry = entry.unwrap();
        let Some(name) = entry
            .file_name()
            .into_string()
            .ok()
            .and_then(|name| name.strip_suffix(".qpk").map(str::to_owned))
        else {
            continue;
        };
        measured.insert(name, entry.metadata().unwrap().len());
    }
    Sizes { lengths: measured }
}

/// Group slot low bits, low bit first: the mask a range's four pieces decode to.
pub(crate) fn pattern(piece: &Piece) -> u8 {
    (0..4).fold(0, |mask, group| {
        mask | (((piece.slots[group] % 2) as u8) << group)
    })
}

pub(crate) fn piece_bytes(root: &Path, piece: &Piece) -> u64 {
    fs::metadata(member(root, piece.slots[0]).join(format!("{}.q42", piece.name)))
        .unwrap()
        .len()
}

/// The real per-pattern half bytes, read from the eight slot directories.
pub(crate) fn masks(root: &Path) -> [u64; 16] {
    let mut loads = [0u64; 16];
    for piece in physical(root).pieces {
        loads[usize::from(pattern(&piece))] += piece_bytes(root, &piece);
    }
    loads
}

/// The worst directed link, priced from real per-pattern half bytes.
pub(crate) fn peak(loads: &[u64; 16]) -> u64 {
    let mut worst = 0;
    for first in 0..4 {
        for second in first + 1..4 {
            for low in 0..2 {
                for high in 0..2 {
                    let mut sum = 0;
                    for (mask, n) in loads.iter().enumerate() {
                        if (mask >> first) & 1 == low && (mask >> second) & 1 == high {
                            sum += n;
                        }
                    }
                    worst = worst.max(sum);
                }
            }
        }
    }
    worst
}

/// Tie a masked placement to the real files: per-pattern halves, folded bucket
/// rows, per-slot bytes and the worst directed link.
pub(crate) fn checked(p: &Placement, root: &Path) -> [u64; 16] {
    let layout = physical(root);
    accounted(p, &layout);
    let loads = masks(root);
    assert_eq!(
        p.mask,
        Some(loads),
        "mask_bytes must report the real per-pattern pieces"
    );
    assert_eq!(
        p.slots, layout.bytes,
        "slot_bytes must report the real per-slot files"
    );
    assert_eq!(p.peak, peak(&loads), "peak_link_bytes is a real link");
    loads
}
