//! Service boundaries for optional compressed packing of sealed main ranges.
//!
//! Packing only replaces stored frame representations; transaction identities,
//! logical positions, cuts, retries and proofs stay intact. These tests own the
//! public service surface: readiness, status accounting, branch, search and
//! subscriber pins, guarded retries, read charges and portable recovery.
//! Lower-level codec and injected-fault checks belong to the engine tests.
use crate::support::*;
use qoredb::TierReadMode;
use qoredb::service::{FramePacking, TierOptions};

#[path = "packing/coded.rs"]
mod coded;
#[path = "packing/continuity.rs"]
mod continuity;
#[path = "packing/costs.rs"]
mod costs;
#[path = "packing/layout.rs"]
mod layout;
#[path = "packing/status.rs"]
mod status;

/// Sealed width. Four small frames keep one range under the 64 KiB target.
pub(crate) const ROWS: usize = 4;

const ALPHABET: &[u8] =
    b"!#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[]^_`abcdefghijklmnopqrstuvwxyz{|}~";

pub(crate) struct Noise(u64);

impl Noise {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn byte(&mut self) -> u8 {
        ALPHABET[(self.next() % ALPHABET.len() as u64) as usize]
    }
}

/// Printable text with no repeated runs: LZ4 finds no matches, so Zstd's
/// entropy coding is the only independent saving and a near copy is one long
/// verbatim match for a dictionary.
pub(crate) fn noise(seed: u64, len: usize) -> String {
    let mut rng = Noise::new(seed);
    let mut text = String::with_capacity(len);
    for _ in 0..len {
        text.push(rng.byte() as char);
    }
    text
}

/// The same text with `edits` bytes changed after a fixed prefix.
pub(crate) fn near_copy(base: &str, seed: u64, edits: usize) -> String {
    let mut bytes = base.as_bytes().to_vec();
    let mut rng = Noise::new(seed);
    for _ in 0..edits {
        let at = 32 + (rng.next() as usize) % (bytes.len() - 32);
        bytes[at] = rng.byte();
    }
    String::from_utf8(bytes).unwrap()
}

pub(crate) fn prefix_copy(base: &str, len: usize) -> String {
    String::from_utf8(base.as_bytes()[..len].to_vec()).unwrap()
}

pub(crate) fn write_store(store: &mut Store, key: &str, payload: &str, time: i64) {
    store
        .commit(&CommitRequest {
            request_id: format!("s{time}"),
            mutations: vec![put(key, payload, time)],
        })
        .unwrap();
}

pub(crate) fn write(c: &mut Client, id: &str, key: &str, payload: &str, time: i64) -> Receipt {
    c.commit(&CommitRequest {
        request_id: id.into(),
        mutations: vec![put(key, payload, time)],
    })
    .unwrap()
}

/// Bind a proven tier directory, compact sealing and the requested packing.
pub(crate) fn serve(
    db: &Path,
    objects: &Path,
    socket: &Path,
    mode: FramePacking,
    rows: usize,
    reads: TierReadMode,
) -> Running {
    let store = Store::open_bound(db, StoreOptions::default(), Some(objects))
        .unwrap()
        .with_tier_reads(reads)
        .unwrap();
    let server = Server::bind_with_tier(
        store,
        socket,
        ServerOptions::default(),
        8,
        MaintenanceOptions::default(),
        Some(PartitionOptions {
            rows,
            hot_rows: 0,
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

/// Reopen packed history with no maintenance, as a paused replacement would.
pub(crate) fn reopen(db: &Path, objects: &Path, socket: &Path) -> Running {
    let store = Store::open_bound(db, StoreOptions::default(), Some(objects)).unwrap();
    let server = Server::bind_with_tier(
        store,
        socket,
        ServerOptions::default(),
        8,
        MaintenanceOptions::default(),
        None,
        TierOptions {
            interval_ms: 1,
            paused: true,
        },
    )
    .unwrap();
    Running::spawn(server, socket)
}

pub(crate) fn wait_for<T>(
    what: &str,
    mut probe: impl FnMut() -> T,
    mut done: impl FnMut(&T) -> bool,
) -> T {
    let deadline = Instant::now() + WAIT;
    loop {
        let value = probe();
        if done(&value) {
            return value;
        }
        assert!(Instant::now() < deadline, "{what} did not settle");
        thread::sleep(Duration::from_millis(5));
    }
}

pub(crate) fn wait_packed(c: &mut Client, head: u64) {
    wait_for(
        "packed coverage",
        || c.packing().unwrap(),
        |s| s.head == head && s.through == head,
    );
}

/// Seed single-Put writes, then serve them with the requested packing.
pub(crate) fn packed_with(
    rows: usize,
    mode: FramePacking,
    seed: impl FnOnce(&mut Store),
    head: u64,
) -> (tempfile::TempDir, Running, Client) {
    let dir = temp();
    let db = dir.path().join("db");
    let objects = dir.path().join("objects");
    let socket = dir.path().join("db.sock");
    fs::create_dir(&objects).unwrap();
    {
        let mut store = Store::create(&db, StoreOptions::default()).unwrap();
        seed(&mut store);
    }
    let server = serve(&db, &objects, &socket, mode, rows, TierReadMode::Whole);
    let mut client = server.client();
    wait_packed(&mut client, head);
    (dir, server, client)
}

pub(crate) fn packed(
    writes: &[(String, String)],
    rows: usize,
    mode: FramePacking,
) -> (tempfile::TempDir, Running, Client) {
    packed_with(
        rows,
        mode,
        |store| {
            for (i, (key, payload)) in writes.iter().enumerate() {
                write_store(store, key, payload, i as i64 + 1);
            }
        },
        writes.len() as u64,
    )
}

pub(crate) fn key_payloads(writes: &[(String, String)], key: &str) -> Vec<String> {
    writes
        .iter()
        .filter(|(k, _)| k == key)
        .map(|(_, p)| p.clone())
        .collect()
}

/// Every visible version of one key, checked by history, exact id and time.
pub(crate) fn assert_history(c: &mut Client, cut: &BranchCut, key: &str, expected: &[String]) {
    let page = c.history(cut, key, 0, PageLimits::default()).unwrap();
    let got: Vec<String> = page
        .items
        .iter()
        .map(|v| v.version.operation.payload().unwrap().to_owned())
        .collect();
    assert_eq!(got, expected, "history of {key}");
    let latest = point(c, cut, key, Selector::Latest).unwrap();
    assert_eq!(
        latest.version.operation.payload(),
        expected.last().map(String::as_str)
    );
    let oldest = point(c, cut, key, Selector::Oldest).unwrap();
    assert_eq!(
        oldest.version.operation.payload(),
        expected.first().map(String::as_str)
    );
    for item in &page.items {
        let id = item.version.id;
        let exact = point(c, cut, key, Selector::Exact(id)).unwrap();
        assert_eq!(exact.version, item.version, "exact {id:?} of {key}");
        if let Some(time) = item.version.event_time {
            let timed = point(c, cut, key, Selector::EventTime(time)).unwrap();
            assert_eq!(timed.version.id, id, "event time {time} of {key}");
        }
    }
}

/// The durable `through` marker must move with the sealed prefix.
pub(crate) fn assert_packed_status(c: &mut Client, head: u64, mode: FramePacking) {
    let info = c.info().unwrap();
    let status = c.packing().unwrap();
    assert_eq!(status.store_id, info.store_id);
    assert_eq!((status.head, status.through), (head, head));
    assert!(
        status.packed_layout,
        "packed history must be marked durably"
    );
    match mode {
        FramePacking::Off => assert!(matches!(&status.mode, FramePacking::Off)),
        FramePacking::Independent => {
            assert!(matches!(&status.mode, FramePacking::Independent))
        }
        FramePacking::Temporal => assert!(matches!(&status.mode, FramePacking::Temporal)),
        FramePacking::Planned => assert!(matches!(&status.mode, FramePacking::Planned)),
        FramePacking::Adaptive => assert!(matches!(&status.mode, FramePacking::Adaptive)),
    }
}
