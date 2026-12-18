use super::*;
use std::{
    io::ErrorKind,
    os::unix::fs::{FileExt, MetadataExt, symlink},
    path::PathBuf,
};
use tempfile::TempDir;

const COUNTS: [usize; 8] = [32, 64, 96, 128, 128, 96, 64, 32];
const WRITES: u16 = 4096;
const META: u32 = 620_000;

struct Fixture {
    _tmp: TempDir,
    root: PathBuf,
    source: PathBuf,
    pin: String,
    half: usize,
    total: usize,
}

impl Fixture {
    fn new(counts: [usize; GENERATIONS]) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        let source = root.join("volume");
        fs::create_dir(&source).unwrap();
        let mut root_bytes = Vec::with_capacity(ROOT_BYTES);
        for &count in &counts {
            let mut header = vec![0u8; ROOT];
            header[..8].copy_from_slice(MAGIC);
            header[8..16].copy_from_slice(&1u64.to_le_bytes());
            header[16..32].copy_from_slice(&[7u8; 16]);
            header[32] = K as u8;
            header[33..35].copy_from_slice(&(SLOTS as u16).to_le_bytes());
            header[35..37].copy_from_slice(&WRITES.to_le_bytes());
            header[37..41].copy_from_slice(&META.to_le_bytes());
            for bit in 0..count {
                header[HEAD + bit / 8] |= 1 << (bit % 8);
            }
            root_bytes.extend(header);
        }
        let pin = crate::sha(&root_bytes);
        for i in 0..COPIES {
            fs::write(source.join(format!("{i}.root")), &root_bytes).unwrap();
        }
        let tables: Vec<usize> = counts
            .iter()
            .map(|count| (count * SECTOR).div_ceil(PAGE) * PAGE)
            .collect();
        let half = tables[..HALF].iter().sum();
        let total = tables.iter().sum();
        let mut keys = vec![0u8; total];
        let mut at = 0;
        for (g, &table) in tables.iter().enumerate() {
            for (j, byte) in keys[at..at + table].iter_mut().enumerate() {
                *byte = (g as u8).wrapping_mul(41).wrapping_add((j % 239) as u8);
            }
            at += table;
        }
        for i in 0..COPIES {
            fs::write(source.join(format!("{i}.keys")), &keys).unwrap();
        }
        for role in 0..PACKS {
            write_pack(&source.join(format!("{role}.pack")), role as u8);
        }
        Self {
            _tmp: tmp,
            root,
            source,
            pin,
            half,
            total,
        }
    }
    fn dest(&self) -> PathBuf {
        self.root.join("split")
    }
}

fn write_pack(path: &Path, tag: u8) {
    let file = File::create(path).unwrap();
    file.set_len(PACK_BYTES as u64).unwrap();
    let boundary = (HALF * SEGMENT) as u64;
    for (offset, byte) in [
        (0, tag),
        (boundary - 1, tag ^ 0x5a),
        (boundary, tag ^ 0xa5),
        (PACK_BYTES as u64 - 1, tag ^ 0xff),
    ] {
        file.write_all_at(&[byte], offset).unwrap();
    }
    file.sync_all().unwrap();
}

type Meta = (u64, u64, u32, u64, u64, i64, i64, i64, i64);

fn meta(path: &Path) -> Meta {
    let m = fs::symlink_metadata(path).unwrap();
    (
        m.dev(),
        m.ino(),
        m.mode(),
        m.nlink(),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
    )
}

fn source_meta(f: &Fixture) -> Vec<(String, Meta)> {
    let mut out = vec![(".".to_owned(), meta(&f.source))];
    for name in entries(&f.source).unwrap() {
        out.push((name.clone(), meta(&f.source.join(name))));
    }
    out
}

fn source_sha(f: &Fixture) -> Vec<(String, String)> {
    names()
        .into_iter()
        .map(|name| {
            let raw = fs::read(f.source.join(&name)).unwrap();
            (name, crate::sha(&raw))
        })
        .collect()
}

fn fails_without_touching_source(f: &Fixture, pin: &str, needle: &str) {
    let before = source_meta(f);
    let dest = f.dest();
    let err = prepare(&f.source, &dest, pin).unwrap_err();
    assert!(err.contains(needle), "{err}");
    assert_eq!(
        fs::symlink_metadata(&dest).unwrap_err().kind(),
        ErrorKind::NotFound
    );
    assert_eq!(source_meta(f), before);
}

#[test]
fn splits_exact_equal_halves_and_leaves_source_unchanged() {
    let f = Fixture::new(COUNTS);
    let before_sha = source_sha(&f);
    let before_meta = source_meta(&f);
    prepare(&f.source, &f.dest(), &f.pin).unwrap();
    let d0 = f.dest().join("0");
    let d1 = f.dest().join("1");
    assert_eq!(entries(&d0).unwrap(), names());
    assert_eq!(entries(&d1).unwrap(), names());
    assert_eq!(f.total, f.half * 2);
    let mut inodes = BTreeSet::new();
    for name in names() {
        let src = fs::read(f.source.join(&name)).unwrap();
        let a = fs::read(d0.join(&name)).unwrap();
        let b = fs::read(d1.join(&name)).unwrap();
        let split = src.len() / 2;
        assert_eq!(a.len(), split, "{name}");
        assert_eq!(b.len(), split, "{name}");
        assert_eq!(a.as_slice(), &src[..split], "{name}");
        assert_eq!(b.as_slice(), &src[split..], "{name}");
        for dir in [&d0, &d1] {
            let m = fs::symlink_metadata(dir.join(&name)).unwrap();
            assert!(m.file_type().is_file(), "{name}");
            assert_eq!(m.nlink(), 1, "{name}");
            assert!(inodes.insert((m.dev(), m.ino())), "{name}");
        }
    }
    assert_eq!(
        fs::metadata(d0.join("0.pack")).unwrap().len(),
        (HALF * SEGMENT) as u64
    );
    assert_eq!(
        fs::metadata(d0.join("0.keys")).unwrap().len(),
        f.half as u64
    );
    assert_eq!(
        fs::metadata(d0.join("0.root")).unwrap().len(),
        (HALF * ROOT) as u64
    );
    assert_eq!(source_sha(&f), before_sha);
    assert_eq!(source_meta(&f), before_meta);
}

#[test]
fn rejects_missing_input() {
    let f = Fixture::new(COUNTS);
    fs::remove_file(f.source.join("1.keys")).unwrap();
    fails_without_touching_source(&f, &f.pin, "unexpected input");
}

#[test]
fn rejects_hardlinked_input() {
    let f = Fixture::new(COUNTS);
    fs::remove_file(f.source.join("1.pack")).unwrap();
    fs::hard_link(f.source.join("0.pack"), f.source.join("1.pack")).unwrap();
    fails_without_touching_source(&f, &f.pin, "ordinary file");
}

#[test]
fn rejects_symlinked_input() {
    let f = Fixture::new(COUNTS);
    fs::remove_file(f.source.join("1.root")).unwrap();
    symlink(f.source.join("2.root"), f.source.join("1.root")).unwrap();
    fails_without_touching_source(&f, &f.pin, "ordinary file");
}

#[test]
fn rejects_unexpected_entry() {
    let f = Fixture::new(COUNTS);
    fs::write(f.source.join("extra"), b"x").unwrap();
    fails_without_touching_source(&f, &f.pin, "unexpected input");
}

#[test]
fn rejects_wrong_root_pin() {
    let f = Fixture::new(COUNTS);
    let mut bad = f.pin.clone();
    bad.replace_range(..1, if f.pin.starts_with('0') { "1" } else { "0" });
    assert_ne!(bad, f.pin);
    fails_without_touching_source(&f, &bad, "pin");
}

#[test]
fn rejects_uneven_key_boundaries() {
    let f = Fixture::new([40, 64, 96, 128, 128, 96, 64, 32]);
    fails_without_touching_source(&f, &f.pin, "uneven key boundaries");
}
