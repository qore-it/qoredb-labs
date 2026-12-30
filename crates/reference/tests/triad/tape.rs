//! Immutable tape of opaque packets for synthetic archive tests.
use rustix::fs::OFlags;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::{
    cell::Cell,
    fmt::Write as _,
    fs::{File, OpenOptions},
    io::Write as _,
    os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};
const MAGIC: [u8; 8] = *b"QORTAPE1";
const HEADER: usize = 8 + 16 + 1 + 8;
const MAX_PACKET: usize = 1024 * 1024;
const MAX_COUNT: usize = 4096;
const CHUNK: usize = 64 * 1024;
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Seal {
    pub role: u8,
    pub count: usize,
    pub size: u64,
    pub digest: String,
}
#[derive(Default, Clone, Debug, Serialize)]
pub(super) struct Work {
    pub packets: usize,
    pub body_bytes: usize,
    pub offset_bytes: usize,
    pub zone_packets: [usize; 4],
    pub zone_body_bytes: [usize; 4],
}
pub(super) struct Tape {
    pinned: Pinned,
    count: usize,
}

pub(super) struct Pinned {
    pub file: File,
    path: PathBuf,
    withdrawn: Cell<bool>,
    dev: u64,
    ino: u64,
    size: u64,
    stamp: (i64, i64),
}
fn check(ok: bool, msg: &str) -> Result<(), String> {
    if ok {
        return Ok(());
    }
    Err(msg.into())
}
fn hex_digest(hasher: Sha256) -> String {
    let mut out = String::with_capacity(64);
    for byte in hasher.finalize().as_slice() {
        write!(out, "{byte:02x}").expect("String write");
    }
    out
}
fn read_exact(file: &File, buf: &mut [u8], at: u64) -> Result<(), String> {
    file.read_exact_at(buf, at).map_err(|e| e.to_string())
}
fn read_u64_at(file: &File, at: u64) -> Result<u64, String> {
    let mut bytes = [0u8; 8];
    read_exact(file, &mut bytes, at)?;
    Ok(u64::from_le_bytes(bytes))
}
fn verify(file: &File, domain: [u8; 16], expected: &Seal) -> Result<(), String> {
    let meta = file.metadata().map_err(|e| format!("meta: {e}"))?;
    let size = meta.len();
    check(size == expected.size, "tape size mismatch")?;
    check(size >= HEADER as u64, "truncated tape header")?;
    let mut head = [0u8; HEADER];
    read_exact(file, &mut head, 0)?;
    check(head[..8] == MAGIC[..], "tape magic mismatch")?;
    check(head[8..24] == domain[..], "tape domain mismatch")?;
    check(head[24] == expected.role, "tape role mismatch")?;
    let count: [u8; 8] = head[25..33].try_into().map_err(|_| "bad count field")?;
    let count = usize::try_from(u64::from_le_bytes(count)).map_err(|_| "count overflow")?;
    let valid = (1..=MAX_COUNT).contains(&count) && count == expected.count;
    check(valid, "invalid tape count")?;
    let payload = HEADER as u64 + (count as u64 + 1) * 8;
    check(payload <= size, "truncated offset table")?;
    let mut previous = read_u64_at(file, HEADER as u64)?;
    check(previous == payload, "payload offset mismatch")?;
    for i in 1..=count {
        let next = read_u64_at(file, HEADER as u64 + i as u64 * 8)?;
        let ok = next >= previous && next - previous <= MAX_PACKET as u64;
        check(ok, "bad extent")?;
        previous = next;
    }
    check(previous == size, "payload length mismatch")?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; CHUNK];
    let mut at = 0u64;
    while at < size {
        let n = (size - at).min(CHUNK as u64) as usize;
        read_exact(file, &mut buffer[..n], at)?;
        hasher.update(&buffer[..n]);
        at += n as u64;
    }
    let same = hex_digest(hasher) == expected.digest;
    check(same, "tape digest mismatch")
}
fn open_read(path: &Path) -> Result<(File, u64, u64), String> {
    let mut options = OpenOptions::new();
    options.read(true);
    options.custom_flags(OFlags::NOFOLLOW.bits() as i32);
    let file = options.open(path).map_err(|e| format!("open tape: {e}"))?;
    let meta = file.metadata().map_err(|e| format!("meta: {e}"))?;
    check(meta.file_type().is_file(), "tape is not a regular file")?;
    check(meta.nlink() == 1, "tape has hard-link aliases")?;
    check(meta.mode() & 0o777 == 0o400, "wrong file mode")?;
    Ok((file, meta.dev(), meta.ino()))
}
pub(super) fn write(
    path: &Path,
    domain: [u8; 16],
    role: u8,
    packets: &[Vec<u8>],
) -> Result<Seal, String> {
    let count = packets.len();
    check((1..=MAX_COUNT).contains(&count), "bad count")?;
    let fits = packets.iter().all(|p| p.len() <= MAX_PACKET);
    check(fits, "packet too large")?;
    let mut head = Vec::with_capacity(HEADER + (count + 1) * 8);
    head.extend_from_slice(&MAGIC);
    head.extend_from_slice(&domain);
    head.push(role);
    head.extend_from_slice(&(count as u64).to_le_bytes());
    let mut at = (HEADER + (count + 1) * 8) as u64;
    head.extend_from_slice(&at.to_le_bytes());
    for packet in packets {
        at += packet.len() as u64;
        head.extend_from_slice(&at.to_le_bytes());
    }
    let mut hasher = Sha256::new();
    hasher.update(&head);
    for packet in packets {
        hasher.update(packet);
    }
    let seal = Seal {
        role,
        count,
        size: at,
        digest: hex_digest(hasher),
    };
    let mut options = OpenOptions::new();
    options.write(true).read(true);
    options.create_new(true).mode(0o600);
    options.custom_flags(OFlags::NOFOLLOW.bits() as i32);
    let mut file = options.open(path).map_err(|e| e.to_string())?;
    file.write_all(&head).map_err(|e| e.to_string())?;
    for packet in packets {
        file.write_all(packet).map_err(|e| e.to_string())?;
    }
    file.set_permissions(std::fs::Permissions::from_mode(0o400))
        .map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    drop(file);
    let (file, _, _) = open_read(path)?;
    verify(&file, domain, &seal)?;
    Ok(seal)
}
impl Seal {
    pub fn verify_bytes(&self) -> u64 {
        // verify parses the header and offsets before its full digest pass.
        self.size + HEADER as u64 + 8 * (self.count as u64 + 1)
    }

    pub(super) fn open(&self, path: &Path, domain: [u8; 16]) -> Result<Tape, String> {
        let pinned = Pinned::open(path, self.size)?;
        verify(&pinned.file, domain, self)?;
        pinned.check_live()?;
        Ok(Tape {
            pinned,
            count: self.count,
        })
    }
}

impl Pinned {
    pub fn open(path: &Path, size: u64) -> Result<Self, String> {
        let (file, dev, ino) = open_read(path)?;
        let meta = file.metadata().map_err(|e| e.to_string())?;
        let pinned = Self {
            file,
            dev,
            ino,
            size,
            path: path.into(),
            withdrawn: Cell::new(false),
            stamp: (meta.ctime(), meta.ctime_nsec()),
        };
        pinned.check_live()?;
        Ok(pinned)
    }

    pub fn check_live(&self) -> Result<(), String> {
        if self.withdrawn.get() {
            return Err("withdrawn installation".into());
        }
        let result = self.check_identity();
        if result.is_err() {
            self.withdrawn.set(true);
        }
        result
    }

    fn check_identity(&self) -> Result<(), String> {
        let meta = self.path.symlink_metadata().map_err(|e| e.to_string())?;
        check(
            meta.is_file()
                && (meta.dev(), meta.ino()) == (self.dev, self.ino)
                && meta.len() == self.size
                && meta.nlink() == 1
                && meta.mode() & 0o777 == 0o400
                && (meta.ctime(), meta.ctime_nsec()) == self.stamp,
            "lost verified installation",
        )
    }
}

impl Tape {
    pub fn check_live(&self) -> Result<(), String> {
        self.pinned.check_live()
    }

    pub fn still_at(&self, path: &Path) -> Result<(), String> {
        self.check_live()?;
        let (_, dev, ino) = open_read(path)?;
        check((dev, ino) == self.identity(), "changed pathname")
    }

    pub(super) fn read(&self, i: usize, work: &mut Work) -> Result<Vec<u8>, String> {
        self.check_live()?;
        check(i < self.count, "packet index outside tape")?;
        let table = HEADER as u64 + (i as u64) * 8;
        let start = read_u64_at(&self.pinned.file, table)?;
        let end = read_u64_at(&self.pinned.file, table + 8)?;
        let ok = end >= start && end - start <= MAX_PACKET as u64;
        check(ok, "bad extent")?;
        let len = usize::try_from(end - start).map_err(|_| "packet length overflow")?;
        let mut bytes = vec![0u8; len];
        read_exact(&self.pinned.file, &mut bytes, start)?;
        self.check_live()?;
        work.packets = work.packets.checked_add(1).ok_or("work overflow")?;
        work.offset_bytes = work.offset_bytes.checked_add(16).ok_or("work overflow")?;
        work.body_bytes = work.body_bytes.checked_add(len).ok_or("work overflow")?;
        Ok(bytes)
    }
    pub(super) fn identity(&self) -> (u64, u64) {
        (self.pinned.dev, self.pinned.ino)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};
    #[test]
    fn rejects_bad_or_changed_tapes() {
        let dir = tempfile::tempdir().unwrap();
        let (path, d) = (dir.path().join("t"), [9u8; 16]);
        let packets = [b"alpha".to_vec(), vec![7u8; 40]];
        let seal = write(&path, d, 4, &packets).unwrap();
        assert_eq!((seal.role, seal.count, seal.size), (4, 2, 102));
        assert_eq!(seal.verify_bytes(), 102 + 33 + 3 * 8);
        let tape = seal.open(&path, d).unwrap();
        let mut work = Work::default();
        assert_eq!(tape.read(0, &mut work).unwrap(), packets[0]);
        assert_eq!(tape.read(1, &mut work).unwrap(), packets[1]);
        let (p, o, b) = (work.packets, work.offset_bytes, work.body_bytes);
        assert_eq!((p, o, b), (2, 32, 45));
        assert!(tape.read(2, &mut work).is_err());
        assert!(seal.open(&path, [8u8; 16]).is_err());
        let alias = dir.path().join("a");
        fs::hard_link(&path, &alias).unwrap();
        assert!(seal.open(&alias, d).is_err());
        fs::remove_file(&alias).unwrap();
        symlink(&path, dir.path().join("l")).unwrap();
        assert!(seal.open(&dir.path().join("l"), d).is_err());
        assert!(seal.open(&dir.path().join("missing"), d).is_err());
        let mut raw = fs::read(&path).unwrap();
        *raw.last_mut().unwrap() ^= 0xff;
        fs::remove_file(&path).unwrap();
        fs::write(&path, raw).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();
        assert!(tape.still_at(&path).is_err());
        assert!(seal.open(&path, d).is_err());
    }
    #[test]
    fn rejects_bad_shapes_and_seals() {
        let dir = tempfile::tempdir().unwrap();
        let (path, d) = (dir.path().join("b"), [0u8; 16]);
        assert!(write(&path, d, 0, &[]).is_err());
        assert!(write(&path, d, 0, &[vec![1u8; MAX_PACKET + 1]]).is_err());
        assert!(write(&path, d, 0, &vec![Vec::new(); MAX_COUNT + 1]).is_err());
        let seal = write(&path, d, 0, &[vec![1], Vec::new()]).unwrap();
        let tape = seal.open(&path, d).unwrap();
        assert!(tape.read(1, &mut Work::default()).unwrap().is_empty());
        let mut changed = seal.clone();
        changed.digest.push('0');
        assert!(changed.open(&path, d).is_err());
        let mut resized = seal;
        resized.size += 1;
        assert!(resized.open(&path, d).is_err());
    }
}
