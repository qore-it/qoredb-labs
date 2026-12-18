//! Split a D053 volume into its two four-generation halves.
use super::super::super::sync;
use rustix::{
    fs::{OFlags, copy_file_range},
    io::Errno,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, Metadata, OpenOptions},
    io::ErrorKind,
    os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt},
    path::Path,
};
const GENERATIONS: usize = 8;
const HALF: usize = GENERATIONS / 2;
const SLOTS: usize = 1536;
const K: usize = 3;
const PACKS: usize = K + 2;
const COPIES: usize = 3;
const HEAD: usize = 73;
const INDEX: usize = HEAD + 32;
const ROOT: usize = INDEX + SLOTS / 2 + 32 * (K + 3);
const ROOT_BYTES: usize = GENERATIONS * ROOT;
const PAGE: usize = 4096;
const SECTOR: usize = 512;
const SEGMENT: usize = 909_312;
const PACK_BYTES: usize = GENERATIONS * SEGMENT;
const MAX_KEYS: usize = GENERATIONS * 32 * 8 * SECTOR;
const MAGIC: &[u8; 8] = b"QDBSEQ01";
const CHUNK: usize = 64 * 1024;
fn io<T>(r: std::io::Result<T>, path: &Path) -> crate::Result<T> {
    r.map_err(|e| format!("{}: {e}", path.display()))
}
fn display(e: std::io::Error) -> String {
    e.to_string()
}
fn flags() -> i32 {
    OFlags::NOFOLLOW.bits() as i32
}
fn need(ok: bool, msg: &str) -> crate::Result<()> {
    if ok { Ok(()) } else { Err(msg.into()) }
}
fn need_at(ok: bool, path: &Path, msg: &str) -> crate::Result<()> {
    need(ok, &format!("{}: {msg}", path.display()))
}
fn same(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.mode() == b.mode()
        && a.nlink() == b.nlink()
        && a.len() == b.len()
        && (a.mtime(), a.mtime_nsec()) == (b.mtime(), b.mtime_nsec())
        && (a.ctime(), a.ctime_nsec()) == (b.ctime(), b.ctime_nsec())
}
fn ordinary(m: Metadata, p: &Path) -> crate::Result<Metadata> {
    need_at(
        m.is_file() && m.nlink() == 1 && m.len() > 0,
        p,
        "not an ordinary file",
    )?;
    Ok(m)
}
fn real_dir(m: Metadata, p: &Path) -> crate::Result<Metadata> {
    need_at(m.is_dir(), p, "not a real directory")?;
    Ok(m)
}
fn check_file(f: &File, p: &Path, s: &Metadata) -> crate::Result<()> {
    let (o, n) = (io(f.metadata(), p)?, io(fs::symlink_metadata(p), p)?);
    need(same(s, &o) && same(s, &n), "file stamp changed")?;
    Ok(())
}
fn open_ro(p: &Path, s: &Metadata) -> crate::Result<File> {
    let mut o = OpenOptions::new();
    o.read(true).custom_flags(flags());
    let f = io(o.open(p), p)?;
    check_file(&f, p, s)?;
    Ok(f)
}
fn read_root(p: &Path, s: &Metadata) -> crate::Result<Vec<u8>> {
    need_at(s.len() == ROOT_BYTES as u64, p, "wrong root size")?;
    let f = open_ro(p, s)?;
    let mut raw = vec![0u8; ROOT_BYTES];
    io(f.read_exact_at(&mut raw, 0), p)?;
    check_file(&f, p, s)?;
    Ok(raw)
}
fn boundaries(root: &[u8]) -> crate::Result<(usize, usize)> {
    let mut sides = [0usize; 2];
    for (g, h) in root.as_chunks::<ROOT>().0.iter().enumerate() {
        let writes = u16::from_le_bytes([h[35], h[36]]) as usize;
        let meta = u32::from_le_bytes(h[37..41].try_into().expect("header")) as usize;
        let keys = h[HEAD..INDEX]
            .iter()
            .fold(0, |n, b| n + b.count_ones() as usize);
        let table = (keys * SECTOR).div_ceil(PAGE) * PAGE;
        let width = (writes * SECTOR + meta).div_ceil(K * PAGE) * PAGE;
        let slots = u16::from_le_bytes([h[33], h[34]]) as usize;
        let valid = &h[..8] == MAGIC && h[32] == K as u8 && slots == SLOTS;
        let valid = valid && (1..=SLOTS * 4).contains(&writes) && meta <= 2 << 20;
        let valid = valid && width == SEGMENT && table != 0;
        need(valid, &format!("generation {g}: invalid header or width"))?;
        sides[usize::from(g >= HALF)] += table;
    }
    need(sides[0] == sides[1], "uneven key boundaries")?;
    let total = sides[0] * 2;
    need(total <= MAX_KEYS, "key total out of bounds")?;
    Ok((sides[0], total))
}
fn names() -> BTreeSet<String> {
    (0..PACKS)
        .map(|i| format!("{i}.pack"))
        .chain((0..COPIES).map(|i| format!("{i}.keys")))
        .chain((0..COPIES).map(|i| format!("{i}.root")))
        .collect()
}
fn entries(dir: &Path) -> crate::Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    for entry in io(fs::read_dir(dir), dir)? {
        let entry = io(entry, dir)?;
        let name = entry.file_name();
        let name = name.to_str().ok_or("non-UTF-8 entry")?.to_owned();
        out.insert(name);
    }
    Ok(out)
}
fn equal_ranges(a: &File, ao: u64, b: &File, bo: u64, len: u64) -> crate::Result<bool> {
    let (mut l, mut r) = (vec![0u8; CHUNK], vec![0u8; CHUNK]);
    let (mut done, mut equal) = (0u64, true);
    while done < len {
        let n = (len - done).min(CHUNK as u64) as usize;
        a.read_exact_at(&mut l[..n], ao + done).map_err(display)?;
        b.read_exact_at(&mut r[..n], bo + done).map_err(display)?;
        equal &= l[..n] == r[..n];
        done += n as u64;
    }
    Ok(equal)
}
fn copy_explicit(src: &File, so: u64, dst: &File, len: u64) -> crate::Result<()> {
    let mut buf = vec![0u8; CHUNK];
    let mut done = 0u64;
    while done < len {
        let n = (len - done).min(CHUNK as u64) as usize;
        src.read_exact_at(&mut buf[..n], so + done)
            .map_err(display)?;
        dst.write_all_at(&buf[..n], done).map_err(display)?;
        done += n as u64;
    }
    Ok(())
}
fn copy_range(src: &File, so: u64, dst: &File, len: u64) -> crate::Result<()> {
    let mut done = 0u64;
    while done < len {
        let (mut a, mut b) = (so + done, done);
        let left = (len - done) as usize;
        match copy_file_range(src, Some(&mut a), dst, Some(&mut b), left) {
            Ok(0) => break,
            Ok(n) if n as u64 <= left as u64 => done += n as u64,
            Ok(_) => return Err("copy_file_range overflow".into()),
            Err(Errno::INTR) => continue,
            Err(e) if unsupported(e) => break,
            Err(e) => return Err(format!("copy_file_range: {e}")),
        }
    }
    if done < len {
        dst.set_len(0).map_err(display)?;
        copy_explicit(src, so, dst, len)?;
    }
    Ok(())
}
fn unsupported(e: Errno) -> bool {
    e == Errno::PERM
        || e == Errno::XDEV
        || e == Errno::NOSYS
        || e == Errno::OPNOTSUPP
        || e == Errno::INVAL
}
fn write_half(p: &Path, src: &File, so: u64, len: u64) -> crate::Result<Metadata> {
    let mut o = OpenOptions::new();
    o.write(true).create_new(true).custom_flags(flags());
    let dst = io(o.open(p), p)?;
    copy_range(src, so, &dst, len)?;
    io(dst.sync_all(), p)?;
    let s = ordinary(io(dst.metadata(), p)?, p)?;
    need_at(s.len() == len, p, "wrong split size")?;
    Ok(s)
}

pub(super) fn prepare(source: &Path, dest: &Path, root_pin: &str) -> crate::Result<()> {
    let dir_stamp = real_dir(io(fs::symlink_metadata(source), source)?, source)?;
    let source_real = io(fs::canonicalize(source), source)?;
    let absent = fs::symlink_metadata(dest).is_err_and(|e| e.kind() == ErrorKind::NotFound);
    need_at(absent, dest, "exists")?;
    let dest_parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let n = dest.file_name().ok_or("missing destination name")?;
    let dest_path = io(fs::canonicalize(dest_parent), dest_parent)?.join(n);
    let ok = dest_path != source_real && !dest_path.starts_with(&source_real);
    need_at(ok, dest, "inside source")?;
    let expected = names();
    need(entries(source)? == expected, "unexpected input entries")?;
    let (mut stamps, mut inputs) = (BTreeMap::new(), BTreeSet::new());
    for name in &expected {
        let path = source.join(name);
        let stamp = ordinary(io(fs::symlink_metadata(&path), &path)?, &path)?;
        let inode = (stamp.dev(), stamp.ino());
        need_at(inputs.insert(inode), &path, "aliased input")?;
        let good = if name.ends_with(".root") {
            stamp.len() == ROOT_BYTES as u64
        } else if name.ends_with(".pack") {
            stamp.len() == PACK_BYTES as u64
        } else {
            stamp.len() <= MAX_KEYS as u64
        };
        need_at(good, &path, "input size out of bounds")?;
        stamps.insert(name.clone(), stamp);
    }
    let mut roots = Vec::with_capacity(COPIES);
    for i in 0..COPIES {
        let name = format!("{i}.root");
        roots.push(read_root(&source.join(&name), &stamps[&name])?);
    }
    need(roots[1] == roots[0] && roots[2] == roots[0], "root copies")?;
    need(crate::sha(&roots[0]) == root_pin, "root pin mismatch")?;
    let (_, key_total) = boundaries(&roots[0])?;
    let key0_path = source.join("0.keys");
    let len = stamps["0.keys"].len();
    need_at(len == key_total as u64, &key0_path, "key size")?;
    let key0 = open_ro(&key0_path, &stamps["0.keys"])?;
    for i in 1..COPIES {
        let name = format!("{i}.keys");
        let path = source.join(&name);
        let len = stamps[&name].len();
        need_at(len == key_total as u64, &path, "key size")?;
        let other = open_ro(&path, &stamps[&name])?;
        let eq = equal_ranges(&key0, 0, &other, 0, key_total as u64)?;
        need(eq, "key mismatch")?;
        check_file(&other, &path, &stamps[&name])?;
    }
    check_file(&key0, &key0_path, &stamps["0.keys"])?;
    io(fs::create_dir(dest), dest)?;
    let (d0, d1) = (dest.join("0"), dest.join("1"));
    io(fs::create_dir(&d0), &d0)?;
    io(fs::create_dir(&d1), &d1)?;
    let mut outputs = BTreeSet::new();
    for roots_only in [false, true] {
        for (name, stamp) in &stamps {
            if name.ends_with(".root") != roots_only {
                continue;
            }
            let src_path = source.join(name);
            let src = open_ro(&src_path, stamp)?;
            let len = stamp.len() / 2;
            for (dir, off) in [(&d0, 0), (&d1, len)] {
                let path = dir.join(name);
                let p = path.as_path();
                let s = write_half(p, &src, off, len)?;
                let ok = same(&s, &io(fs::symlink_metadata(p), p)?);
                need_at(ok, p, "stamp changed")?;
                let inode = (s.dev(), s.ino());
                let ok = !inputs.contains(&inode) && outputs.insert(inode);
                need_at(ok, p, "aliased output")?;
                let out = open_ro(p, &s)?;
                let eq = equal_ranges(&src, off, &out, 0, len)?;
                need(eq, "readback differs")?;
                check_file(&out, p, &s)?;
            }
            check_file(&src, &src_path, stamp)?;
        }
        sync(&d0)?;
        sync(&d1)?;
    }
    let dest_names: BTreeSet<String> = ["0", "1"].into_iter().map(str::to_owned).collect();
    let ok = entries(&d0)? == expected && entries(&d1)? == expected;
    need(ok && entries(dest)? == dest_names, "destination entries")?;
    for (name, stamp) in &stamps {
        let path = source.join(name);
        let m = io(fs::symlink_metadata(&path), &path)?;
        need_at(same(stamp, &m), &path, "source changed")?;
    }
    let ok = same(&dir_stamp, &io(fs::symlink_metadata(source), source)?);
    need(ok, "source changed")?;
    sync(dest)?;
    sync(dest_parent)?;
    Ok(())
}
#[cfg(test)]
mod tests;
