//! Independent answers and the real bytes under the eight slot directories.
use super::*;

/// The shared workload's pinned answers, comparable across stores and modes.
pub(crate) type EventRow = (String, Vec<(VersionId, Option<String>)>);
pub(crate) type VersionRow = (String, Option<(VersionId, Option<String>)>);

#[derive(Debug, PartialEq)]
pub(crate) struct Answers {
    pub(crate) items: Vec<EventRow>,
    pub(crate) events: usize,
    pub(crate) versions: Vec<VersionRow>,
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

pub(crate) fn assert_answers(c: &mut Client, cut: &BranchCut, want: &Answers) {
    let got = answers(c, cut);
    assert_eq!(got.items, want.items, "feed contents differ");
    assert_eq!(got.events, want.events, "audit counts differ");
    assert_eq!(got.versions, want.versions, "point answers differ");
}

/// The independent answer for the same closed seed, read with no tier at all.
pub(crate) fn reference(source: &Path) -> Answers {
    let dir = copy(source);
    let root = dir.path();
    let mut running = Running::legacy(&root.join("ref.sock"), &root.join("db"), Legacy::Bind);
    let mut c = running.client();
    let cut = c.pin("main", None).unwrap();
    let found = answers(&mut c, &cut);
    running.stop();
    found
}

/// Read every real extent file: `(slot, name)` to exact bytes.
pub(crate) fn read_extents(root: &Path) -> BTreeMap<(usize, String), Vec<u8>> {
    let mut files = BTreeMap::new();
    for slot in 0..SLOTS {
        for entry in fs::read_dir(member(root, slot)).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let stem = name
                .strip_suffix(".qex")
                .unwrap_or_else(|| panic!("slot {slot} holds a non-extent coded file: {name}"));
            assert_eq!(stem.len(), 64, "an extent is named by 64 hex digits");
            assert!(
                stem.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                "extent ids are lowercase hex: {stem}"
            );
            files.insert((slot, stem.to_owned()), fs::read(entry.path()).unwrap());
        }
    }
    files
}

/// Every physical extent byte once.
pub(crate) fn total(files: &BTreeMap<(usize, String), Vec<u8>>) -> u64 {
    files.values().map(|bytes| bytes.len() as u64).sum()
}

/// Compare each named extent file on disk, without a directory listing race.
pub(crate) fn assert_files(root: &Path, expected: &BTreeMap<(usize, String), Vec<u8>>) {
    for ((slot, name), bytes) in expected {
        let path = member(root, *slot).join(format!("{name}.qex"));
        let now = fs::read(&path).unwrap_or_else(|e| panic!("missing {}: {e}", path.display()));
        assert_eq!(&now, bytes, "extent file changed: slot {slot} {name}");
    }
}

/// Require exactly the control's extent files, byte for byte.
pub(crate) fn check_files(root: &Path, expected: &BTreeMap<(usize, String), Vec<u8>>) {
    let actual = read_extents(root);
    assert_eq!(
        actual.keys().collect::<Vec<_>>(),
        expected.keys().collect::<Vec<_>>(),
        "the extent names or populated slots differ from the control"
    );
    for (key, bytes) in expected {
        assert_eq!(
            actual.get(key).map(Vec::len),
            Some(bytes.len()),
            "extent file length differs for {key:?}"
        );
        assert!(
            actual.get(key) == Some(bytes),
            "extent file is not the exact concatenation of the control's half-shards: {key:?}"
        );
    }
}

pub(crate) fn group_files(root: &Path, group: u8) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for slot in group_slots(group) {
        for entry in fs::read_dir(member(root, slot)).unwrap() {
            let path = entry.unwrap().path();
            if !path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with('.'))
            {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

pub(crate) fn move_members(root: &Path, mask: u8, hide: bool) {
    for slot in 0..SLOTS {
        if mask & (1 << slot) != 0 {
            let from = member(root, slot);
            let to = root.join(format!("offline-{slot}"));
            if hide {
                fs::rename(from, to).unwrap();
            } else {
                fs::rename(to, from).unwrap();
            }
        }
    }
}

/// Every committed position of the shared workload is sealed first.
pub(crate) fn seal_backlog(root: &Path, positions: usize) -> u64 {
    let mut server = bind(root, Plan::coded().seal_only()).unwrap();
    let mut c = server.client();
    wait_sealed(&mut c, positions as u64);
    let status = c.partitions().unwrap();
    assert_eq!(status.info.through, positions as u64);
    assert_eq!(status.info.partitions, (positions / ROWS) as u64);
    server.stop();
    status.info.partitions
}

/// The exact totals a healthy extent prefix must report.
pub(crate) struct Expected {
    pub(crate) width: usize,
    pub(crate) ranges: u64,
    pub(crate) through: u64,
    pub(crate) bytes: u64,
    pub(crate) coded: u64,
}

impl Expected {
    pub(crate) fn closed(sizes: &Sizes, width: usize) -> Self {
        Self {
            width,
            ranges: sizes.ranges(),
            through: ROWS as u64 * sizes.ranges(),
            bytes: sizes.bytes(),
            coded: sizes.coded(),
        }
    }
}

pub(crate) fn assert_status(state: &CodeExtentStatus, want: &Expected, files: usize) {
    assert_eq!(state.width, want.width as u64, "extent width changed");
    assert!(state.durable, "an installed extent prefix is durable");
    assert_eq!(state.external_ranges, want.ranges);
    assert_eq!(state.external_through, want.through);
    assert_eq!(state.head, want.through);
    assert_eq!(state.external_bytes, want.bytes);
    assert_eq!(state.marker_bytes, 64, "one 64-byte extent marker");
    assert_eq!(
        state.reference_bytes,
        76 * want.ranges,
        "76 reference bytes per logical range"
    );
    assert_eq!(
        state.extents,
        want.ranges.div_ceil(want.width as u64),
        "extents cover whole widths"
    );
    assert_eq!(
        state.files, files as u64,
        "files are the real physical files"
    );
    assert_eq!(
        state.coded_bytes, want.coded,
        "every stored half-shard once"
    );
}

pub(crate) fn store_extents(store: &Store) -> CodeExtentStatus {
    store.code_extents().unwrap()
}

pub(crate) fn store_id(c: &mut Client) -> StoreId {
    c.store_id()
}
