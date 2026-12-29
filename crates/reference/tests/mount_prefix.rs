//! Read preselected D071 windows in place. File admission is separate from a
//! hot lookup. Two holders of an old record are not two new votes.
use qoredb::{
    StoreId,
    handoff::{branches::Write, owner::digest},
    quorum::{Config, Head, Verdict},
};
use qoredb_goals::{
    canonical::sha256_hex,
    order::{native, wave::Shape},
};
use rustix::fs::OFlags;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::BTreeSet,
    fs::File,
    os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt},
    path::Path,
};

const REPORT: &str = "ba7964654b71db187be0e48d141c42337ae7cc5319bd82cded14c62feaee0918";
const PLAN: &[u8] = include_bytes!("../../../docs/research/resident-protocol.md");
const PAGE: usize = 4096;
const WIDTH: usize = 8;
const HEADER: usize = 74;
const WINDOWS: usize = 3;
const SEAL: usize = 136;

#[path = "mount_prefix/contact.rs"]
mod contact;

#[derive(Debug, Deserialize, Serialize, PartialEq)]
struct Entry(u64, usize, usize, String, Verdict);

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct Key(u8, i64, usize, u16);

#[derive(Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Page {
    schema: String,
    config: Config,
    term: u64,
    parent: Head,
    tip: Head,
    previous: Option<String>,
    proof: Option<[u8; 2]>,
    body_bytes: usize,
    body_sha256: String,
    requests: Vec<Entry>,
    keys: Vec<Key>,
}

#[derive(Deserialize)]
struct Input {
    id: u64,
    writes: Vec<Write>,
}

// This is all a lookup gets in addition to the bound file handle and scope.
// In particular no page, key inventory, body, or verdict is cached here.
#[derive(Clone)]
struct Locator {
    offset: u64,
    stamp: String,
}

struct Expected {
    id: u64,
    outcome: Verdict,
    bytes: Vec<u8>,
    writes: Vec<Write>,
}

struct Archive {
    file: File,
    index: Vec<Locator>,
    // Full decode for the test oracle only; not passed to mount or fetch.
    expected: Vec<Expected>,
}

fn pinned(path: &Path, pin: &str, cap: usize) -> (File, Vec<u8>) {
    assert_eq!(path.canonicalize().unwrap(), path);
    let file = File::options()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(path)
        .unwrap();
    let meta = file.metadata().unwrap();
    assert!(meta.is_file() && meta.nlink() == 1 && (1..=cap as u64).contains(&meta.len()));
    let mut bytes = vec![0; meta.len() as usize];
    file.read_exact_at(&mut bytes, 0).unwrap();
    assert_eq!(sha256_hex(&bytes), pin);
    (file, bytes)
}

fn directory(bytes: &[u8], stamp: &str, domain: StoreId, index: usize) -> Option<Page> {
    if bytes.len() != PAGE || sha256_hex(bytes) != stamp {
        return None;
    }
    let n = u32::from_le_bytes(bytes[..4].try_into().ok()?) as usize;
    let page: Page = serde_json::from_slice(bytes.get(4..4 + n)?).ok()?;
    if page.schema != "quorum/indexed/v1"
        || page.config.domain != domain
        || page.term == 0
        || page.parent.slot != (index * WIDTH) as u64
        || page.tip.slot != ((index + 1) * WIDTH) as u64
        || page.requests.len() != WIDTH
        || page.keys.len() > 4 * WIDTH
        || page.body_bytes > 5 * PAGE
        || !page.body_bytes.is_multiple_of(PAGE)
        || page.body_bytes == 0
        || !page.keys.windows(2).all(|p| p[0].0 < p[1].0)
        || page.keys.iter().any(|k| k.2 >= WIDTH || k.3 >= 4)
        || bytes[4 + n..].iter().any(|b| *b != 0)
    {
        return None;
    }
    let mut at = 0;
    for Entry(_, start, len, _, _) in &page.requests {
        if *len == 0 || *start != at {
            return None;
        }
        at = at.checked_add(*len)?;
        if at > page.body_bytes {
            return None;
        }
    }
    Some(page)
}

fn genesis(domain: StoreId) -> Head {
    Head {
        slot: 0,
        digest: digest(&domain.to_string()),
        policy: 0,
    }
}

fn admit(root: &Path, report: &native::Report, shape: Shape, member: u8) -> Archive {
    let sample = report
        .samples
        .iter()
        .filter(|s| s.shape == shape && s.policy == 255 && s.member == member)
        .collect::<Vec<_>>();
    assert_eq!(sample.len(), 1);
    let sample = sample[0];
    let name = format!("{shape:?}-255-{member}.q71");
    let (file, bytes) = pinned(
        &root.join(name),
        &sample.file_sha256,
        WINDOWS * 7 * PAGE + SEAL,
    );
    let domain = StoreId(report.domain);
    let mut index = Vec::new();
    let mut expected = Vec::new();
    let mut previous = "0".repeat(64);
    let mut head = genesis(domain);
    let mut offset = 0;
    let mut ids = BTreeSet::new();
    let mut keys = BTreeSet::new();
    for (i, len) in sample.frames.iter().copied().enumerate() {
        assert!((2 * PAGE as u64..=7 * PAGE as u64).contains(&len));
        let frame = &bytes[offset..offset + len as usize];
        assert_eq!(&frame[..4], b"Q71R");
        assert_eq!(&frame[4..6], &[member, 255]);
        assert_eq!(&frame[10..HEADER], previous.as_bytes());
        let end = frame.len() - 64;
        assert_eq!(&frame[end..], sha256_hex(&frame[..end]).as_bytes());
        previous = sha256_hex(frame);
        let raw = &frame[HEADER..HEADER + PAGE];
        let stamp = sha256_hex(raw);
        let page = directory(raw, &stamp, domain, i).unwrap();
        assert_eq!(page.parent, head);
        assert_eq!(
            page.previous.as_ref(),
            index.last().map(|l: &Locator| &l.stamp)
        );
        assert_eq!(page.proof, (i > 0).then_some([0, 1]));
        assert_eq!(
            u32::from_le_bytes(frame[6..10].try_into().unwrap()) as usize,
            PAGE + page.body_bytes
        );
        let body = &frame[HEADER + PAGE..HEADER + PAGE + page.body_bytes];
        assert_eq!(sha256_hex(body), page.body_sha256);
        let mut rows = Vec::new();
        for (slot, Entry(id, start, n, body_pin, outcome)) in page.requests.iter().enumerate() {
            let input = &body[*start..*start + *n];
            assert_eq!(sha256_hex(input), *body_pin);
            let fields: Input = serde_json::from_slice(input).unwrap();
            assert_eq!(fields.id, *id);
            assert!(ids.insert(*id));
            if *outcome == Verdict::Committed {
                for (ordinal, w) in fields.writes.iter().enumerate() {
                    assert!(keys.insert(w.key), "fixture must not overwrite");
                    rows.push(Key(w.key, w.time, slot, ordinal as u16));
                }
            }
            expected.push(Expected {
                id: *id,
                outcome: *outcome,
                bytes: input.to_vec(),
                writes: fields.writes,
            });
        }
        rows.sort();
        assert_eq!(page.keys, rows);
        index.push(Locator {
            offset: (offset + HEADER) as u64,
            stamp,
        });
        head = page.tip;
        offset += frame.len();
    }
    let seal = &bytes[offset..];
    assert_eq!(seal.len(), SEAL);
    assert_eq!(&seal[..8], &[b'Q', b'7', b'1', b'S', member, 255, 0, 1]);
    assert_eq!(&seal[8..72], previous.as_bytes());
    assert_eq!(&seal[72..], head.digest.as_bytes());
    Archive {
        file,
        index,
        expected,
    }
}

fn mount(domain: StoreId, chain: &[(&File, &Locator)]) -> Option<Vec<Page>> {
    if chain.len() != WINDOWS {
        return None;
    }
    let mut pages = Vec::new();
    let mut head = genesis(domain);
    let mut previous = None;
    for (i, (file, locator)) in chain.iter().enumerate() {
        let mut buffer = [0; PAGE];
        file.read_exact_at(&mut buffer, locator.offset).ok()?;
        let page = directory(&buffer, &locator.stamp, domain, i)?;
        if page.parent != head
            || page.previous.as_ref() != previous
            || page.proof != (i > 0).then_some([0, 1])
            || pages
                .first()
                .is_some_and(|first: &Page| first.config != page.config || first.term != page.term)
        {
            return None;
        }
        head = page.tip.clone();
        previous = Some(&locator.stamp);
        pages.push(page);
    }
    Some(pages)
}

trait Source {
    fn load(&self, bytes: &mut [u8], offset: u64) -> std::io::Result<()>;
}

impl Source for File {
    fn load(&self, bytes: &mut [u8], offset: u64) -> std::io::Result<()> {
        self.read_exact_at(bytes, offset)
    }
}

fn fetch(file: &impl Source, loc: &Locator, entry: &Entry) -> Option<Vec<u8>> {
    let Entry(_, start, len, pin, _) = entry;
    let offset = loc
        .offset
        .checked_add(PAGE as u64)?
        .checked_add(*start as u64)?;
    let mut bytes = vec![0; *len];
    file.load(&mut bytes, offset).ok()?;
    (sha256_hex(&bytes) == *pin).then_some(bytes)
}

#[derive(Default, Serialize)]
struct Work {
    admission_bytes: u64,
    largest_file: u64,
    directories: usize,
    requests: usize,
    body_bytes: usize,
    max_body: usize,
    max_offset_span: usize,
    present: usize,
    absent: usize,
    ranges: usize,
    decisions: usize,
    missing_ids: usize,
    mixed_paths: usize,
}

fn compare(pages: &[Page], expected: &[Expected], work: &mut Work) {
    for cut in 0..=expected.len() {
        let visible = &expected[..cut];
        let full: BTreeSet<u8> = visible
            .iter()
            .filter(|r| r.outcome == Verdict::Committed)
            .flat_map(|r| r.writes.iter().map(|w| w.key))
            .collect();
        let from_index: BTreeSet<u8> = pages
            .iter()
            .flat_map(|page| {
                page.keys
                    .iter()
                    .filter(move |k| page.parent.slot as usize + k.2 < cut)
                    .map(|k| k.0)
            })
            .collect();
        assert_eq!(full, from_index);
        for key in 0..255u8 {
            if from_index.contains(&key) {
                work.present += 1;
            } else {
                work.absent += 1;
            }
            let end = key.saturating_add(8);
            let empty = !visible.iter().any(|r| {
                r.outcome == Verdict::Committed
                    && r.writes.iter().any(|w| (key..end).contains(&w.key))
            });
            assert_eq!(empty, from_index.range(key..end).next().is_none());
            work.ranges += 1;
        }
        for id in expected.iter().map(|e| e.id).chain([u64::MAX]) {
            let found = pages
                .iter()
                .flat_map(|p| &p.requests)
                .take(cut)
                .enumerate()
                .find(|(_, entry)| entry.0 == id)
                .map(|(i, e)| (i + 1, e.4));
            let want = visible
                .iter()
                .enumerate()
                .find(|(_, e)| e.id == id)
                .map(|(i, e)| (i + 1, e.outcome));
            assert_eq!(found, want);
            if found.is_some() {
                work.decisions += 1;
            } else {
                work.missing_ids += 1;
            }
        }
    }
}

#[test]
fn short_and_damaged_bytes_are_not_negative_answers() {
    let raw = [0xff; PAGE];
    assert!(directory(&raw, &sha256_hex(&raw), StoreId([0; 16]), 0).is_none());
    assert!(directory(&raw[..100], "", StoreId([0; 16]), 0).is_none());
    let file = tempfile::tempfile().unwrap();
    let entry = Entry(1, 0, 3, sha256_hex(b"abc"), Verdict::Committed);
    let loc = Locator {
        offset: 0,
        stamp: String::new(),
    };
    assert!(fetch(&file, &loc, &entry).is_none());
    file.write_all_at(b"abc", PAGE as u64).unwrap();
    assert_eq!(fetch(&file, &loc, &entry).unwrap(), b"abc");
    file.write_all_at(b"d", PAGE as u64 + 1).unwrap();
    assert!(fetch(&file, &loc, &entry).is_none());
}

#[test]
#[ignore = "requires the four pinned D071 adaptive archives, not a live store"]
fn retained_d071_mount_prefix_uses_only_checked_directories() {
    let root = std::env::var_os("QOREDB_MOUNT_SOURCE").expect("provide retained D071 directory");
    let root = Path::new(&root);
    let (_, raw) = pinned(&root.join("report.json"), REPORT, 4 << 20);
    let report: native::Report = serde_json::from_slice(&raw).unwrap();
    assert_eq!(report.schema, native::SCHEMA);
    assert_eq!(report.qualification, "none");
    assert_eq!(report.samples.len(), 20);
    let domain = StoreId(report.domain);
    let mut work = Work::default();
    for shape in native::SHAPES {
        let archives = [0, 1].map(|m| admit(root, &report, shape, m));
        for a in &archives {
            let size = a.file.metadata().unwrap().len();
            work.admission_bytes += size;
            work.largest_file = work.largest_file.max(size);
        }
        // Alternate the backing file at each cut. Both paths must produce
        // the same decisions and ordered contents as a full single-file decode.
        for start in 0..2 {
            let route: Vec<_> = (0..WINDOWS)
                .map(|i| {
                    let a = &archives[(start + i) % 2];
                    (&a.file, &a.index[i])
                })
                .collect();
            let pages = mount(domain, &route).unwrap();
            compare(&pages, &archives[start].expected, &mut work);
            work.mixed_paths += 1;
            for (i, page) in pages.iter().enumerate() {
                let (file, loc) = route[i];
                work.directories += 1;
                for (j, entry) in page.requests.iter().enumerate() {
                    let bytes = fetch(file, loc, entry).unwrap();
                    assert_eq!(bytes, archives[start].expected[i * WIDTH + j].bytes);
                    work.requests += 1;
                    work.body_bytes += bytes.len();
                    work.max_body = work.max_body.max(bytes.len());
                    work.max_offset_span = work.max_offset_span.max(entry.1 + entry.2);
                }
            }
            assert!(mount(domain, &route[..2]).is_none());
            let mut wrong = route.clone();
            wrong.swap(0, 1);
            assert!(mount(domain, &wrong).is_none());
            let mut changed = domain;
            changed.0[0] ^= 1;
            assert!(mount(changed, &route).is_none());
            let mut bad = route[1].1.clone();
            bad.offset += 1;
            wrong = route.clone();
            wrong[1].1 = &bad;
            assert!(mount(domain, &wrong).is_none());
            let single = &pages[0];
            let mut stripped = serde_json::to_value(single).unwrap();
            stripped["requests"].as_array_mut().unwrap().pop();
            let bytes = serde_json::to_vec(&stripped).unwrap();
            let mut raw = [0; PAGE];
            raw[..4].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
            raw[4..4 + bytes.len()].copy_from_slice(&bytes);
            assert!(directory(&raw, &sha256_hex(&raw), domain, 0).is_none());
        }
    }
    assert_eq!((work.directories, work.requests), (12, 96));
    println!(
        "\nQOREDB_MOUNT_FILES {}",
        json!({"schema":"qoredb-goals/resident-files/v1",
        "protocol_sha256":sha256_hex(PLAN),"source_sha256":REPORT,"synthetic":true,
        "qualification_evidence":false,"promotion":false,"deployment_authorized":false,
        "hot_directory_bytes":PAGE,"locator_bytes":8+64,"work":work})
    );
}
