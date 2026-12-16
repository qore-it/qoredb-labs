//! Range lengths from one plain object per range, and the single-file control.
use super::*;

/// Original object length of every sealed range, measured by one plain
/// directory file per range on a private copy of the same closed seed.
pub(crate) fn sizes(source: &Path, positions: usize) -> Sizes {
    sizes_after(source, positions, positions)
}

/// The same measurement after replaying `positions..extra` on that copy, so a
/// grown prefix keeps the original store's exact frame bytes.
pub(crate) fn sizes_after(source: &Path, positions: usize, extra: usize) -> Sizes {
    let dir = copy(source);
    let root = dir.path();
    if extra > positions {
        let mut store = Store::open(root.join("db"), StoreOptions::default()).unwrap();
        for index in positions..extra {
            let receipt = store
                .commit(&request(&format!("w{index}"), ramp_put(index)))
                .unwrap();
            assert_eq!(receipt.sequence, index as u64 + 1);
        }
        drop(store);
    }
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
    ready(&mut c, extra as u64);
    running.stop();
    let mut order = Vec::new();
    for entry in fs::read_dir(root.join("tier")).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name().to_string_lossy().ends_with(".qpk") {
            order.push(entry.metadata().unwrap().len());
        }
    }
    order.sort_unstable();
    assert_eq!(order.len(), extra / ROWS, "one plain object per range");
    assert!(
        order.windows(2).all(|pair| pair[0] < pair[1]),
        "the ramp seed must seal strictly longer ranges"
    );
    Sizes { order }
}

pub(crate) struct Sizes {
    /// Range lengths in seal order.
    pub(crate) order: Vec<u64>,
}

impl Sizes {
    pub(crate) fn ranges(&self) -> u64 {
        self.order.len() as u64
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.order.iter().sum()
    }

    pub(crate) fn odd(&self) -> u64 {
        self.order.iter().filter(|len| *len % 2 == 1).count() as u64
    }

    /// Every stored half-shard byte, four groups over every range.
    pub(crate) fn coded(&self) -> u64 {
        4 * self.order.iter().map(|len| len.div_ceil(2)).sum::<u64>()
    }

    pub(crate) fn ranges_at(&self, width: usize) -> Vec<u64> {
        self.order
            .chunks(width)
            .map(|chunk| chunk.len() as u64)
            .collect()
    }

    /// Logical object bytes per grouped transfer.
    pub(crate) fn chunk_bytes(&self, width: usize) -> Vec<u64> {
        self.order
            .chunks(width)
            .map(|chunk| chunk.iter().sum())
            .collect()
    }
}

/// One sealed range as the conventional control holds it.
pub(crate) struct Row {
    pub(crate) digest: [u8; 32],
    pub(crate) hex: String,
    /// The slot this range uses in each of the four roles, in role order.
    pub(crate) slots: [usize; GROUPS],
    pub(crate) half: u64,
}

/// The conventional single-file layout of the same closed seed.
pub(crate) struct Control {
    pub(crate) rows: Vec<Row>,
    pub(crate) files: BTreeMap<(usize, String), Vec<u8>>,
    pub(crate) created: u64,
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(2 * bytes.len());
    for byte in bytes {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

fn digest_bytes(name: &str) -> [u8; 32] {
    assert_eq!(name.len(), 64, "a coded piece is named by its digest");
    let mut digest = [0u8; 32];
    for (index, pair) in name.as_bytes().chunks(2).enumerate() {
        let text = std::str::from_utf8(pair).unwrap();
        digest[index] = u8::from_str_radix(text, 16).unwrap();
    }
    digest
}

/// Digest to `(slot, length)` rows exactly as the eight directories hold them.
fn scan(root: &Path) -> BTreeMap<String, Vec<(usize, u64)>> {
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
            assert_eq!(base.len(), 64);
            map.entry(base)
                .or_default()
                .push((slot, entry.metadata().unwrap().len()));
        }
    }
    map
}

/// Seal the same closed seed with one individual coded file per range.
pub(crate) fn control(source: &Path, sizes: &Sizes) -> Control {
    let dir = copy(source);
    let root = dir.path();
    let positions = ROWS as u64 * sizes.ranges();
    // Both arms plan from the same sealed backlog, so the slots match.
    assert_eq!(seal_backlog(root, positions as usize), sizes.ranges());
    let mut server = bind(root, Plan::coded()).unwrap();
    let mut c = server.client();
    ready(&mut c, positions);
    let status = c.tier_code().unwrap();
    let state = c.code_extents().unwrap();
    assert_eq!(
        (
            state.width,
            state.extents,
            state.files,
            state.reference_bytes
        ),
        (0, 0, 0, 0),
        "the control keeps no extents"
    );
    assert_eq!(status.external_ranges, sizes.ranges());
    assert_eq!(status.external_bytes, sizes.bytes());
    let group = workers(&mut c);
    assert_eq!(
        group.transfers,
        sizes.ranges(),
        "the conventional control publishes one range per transfer"
    );
    assert_eq!(group.max_transfer_ranges, 1);
    assert_eq!(
        group.max_transfer_bytes,
        *sizes.order.iter().max().unwrap(),
        "a transfer is charged its logical object bytes"
    );
    assert_eq!((group.scrub_batch, group.scrub_lanes), (0, 0));
    server.stop();

    let mut found = scan(root);
    assert_eq!(found.len(), sizes.order.len(), "one coded object per range");
    let mut rows = Vec::new();
    let mut files = BTreeMap::new();
    for (name, mut pieces) in std::mem::take(&mut found) {
        assert_eq!(pieces.len(), GROUPS, "four group pieces for {name}");
        pieces.sort_unstable();
        let mut by_group = [0usize; GROUPS];
        let mut seen = [false; GROUPS];
        let mut half = 0;
        for (slot, len) in pieces {
            let group = slot / 2;
            assert!(!seen[group], "one coded piece per group: {name}");
            seen[group] = true;
            by_group[group] = slot;
            half = len;
            files.insert(
                (slot, name.clone()),
                fs::read(member(root, slot).join(format!("{name}.q42"))).unwrap(),
            );
        }
        let digest = digest_bytes(&name);
        // Coded roles rotate through the four groups, starting at digest[0].
        let slots = std::array::from_fn(|role| by_group[(usize::from(digest[0]) + role) % GROUPS]);
        rows.push(Row {
            digest,
            hex: name,
            slots,
            half,
        });
    }
    rows.sort_by_key(|row| row.half);
    assert_eq!(rows.len(), sizes.order.len());
    for (row, len) in rows.iter().zip(&sizes.order) {
        assert_eq!(
            row.half,
            len.div_ceil(2),
            "each piece is one half of its {} byte range",
            len
        );
    }
    let mut halves: Vec<u64> = rows.iter().map(|row| row.half).collect();
    halves.dedup();
    assert_eq!(
        halves.len(),
        rows.len(),
        "ranges seal in strictly growing order"
    );
    Control {
        rows,
        files,
        created: status.created,
    }
}

pub(crate) struct Chunk {
    pub(crate) name: String,
    pub(crate) rows: Vec<usize>,
}

impl Control {
    /// The durable extent id and its ranges, in seal order.
    pub(crate) fn chunks(&self, width: usize) -> Vec<Chunk> {
        let mut chunks = Vec::new();
        let mut start = 0;
        while start < self.rows.len() {
            let end = (start + width).min(self.rows.len());
            let mut hash = Sha256::new();
            hash.update(EXTENT_TAG);
            let mut rows = Vec::new();
            for row in &self.rows[start..end] {
                hash.update(row.digest);
                for slot in row.slots {
                    hash.update([slot as u8]);
                }
                rows.push(start + rows.len());
            }
            chunks.push(Chunk {
                name: hex(hash.finalize().as_slice()),
                rows,
            });
            start = end;
        }
        chunks
    }

    /// The real name and bytes of every populated slot in every extent.
    pub(crate) fn expected(&self, width: usize) -> BTreeMap<(usize, String), Vec<u8>> {
        let mut expected = BTreeMap::new();
        for chunk in self.chunks(width) {
            for slot in 0..SLOTS {
                let mut bytes = Vec::new();
                let mut present = false;
                for &index in &chunk.rows {
                    let row = &self.rows[index];
                    if let Some(piece) = self.files.get(&(slot, row.hex.clone())) {
                        bytes.extend(piece);
                        present = true;
                    }
                }
                if present {
                    expected.insert((slot, chunk.name.clone()), bytes);
                }
            }
        }
        expected
    }
}
