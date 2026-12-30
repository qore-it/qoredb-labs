//! Immutable 16-zone files of fixed 512 B sectors for the folio protocol test.
//! Assumes a trusted storage fencer and immutable files; makes no claims of
//! secure storage. Readers pin metadata and diagnose loss; they hold no
//! resident sector map and read only the selected sector.
use rustix::fs::OFlags;
use sha2::{Digest as _, Sha256};
use std::{
    cell::Cell,
    fs::{File, OpenOptions, Permissions},
    io::Write as _,
    os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};
const SECTOR: usize = 512;
const CHUNK: usize = 64 * 1024;
const NOFOLLOW: i32 = OFlags::NOFOLLOW.bits() as i32;
const DOMAIN: &[u8] = b"qoredb-folio-sector-v1";

pub(super) type Page = [u8; 512];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Seal {
    pub count: usize,
    pub digest: [u8; 32],
}

pub(super) struct Reader {
    f: File,
    path: PathBuf,
    id: (u64, u64),
    size: u64,
    ctime: (i64, i64),
    count: usize,
    lost: Cell<bool>,
}

fn check(ok: bool, msg: &str) -> Result<(), String> {
    if ok { Ok(()) } else { Err(msg.into()) }
}

fn hasher(z: usize, count: usize) -> Sha256 {
    let mut h = Sha256::new();
    h.update(DOMAIN);
    h.update((z as u64).to_le_bytes());
    h.update((count as u64).to_le_bytes());
    h
}

fn digest_of(h: Sha256) -> [u8; 32] {
    h.finalize().as_slice().try_into().expect("sha256 length")
}

pub(super) fn write(dir: &Path, z: usize, pages: &[Page]) -> Seal {
    let count = pages.len();
    let mut h = hasher(z, count);
    for page in pages {
        h.update(page);
    }
    let digest = digest_of(h);
    let seal = Seal { count, digest };
    let path = dir.join(format!("{z}.bin"));
    let mut options = OpenOptions::new();
    options.write(true).read(true).create_new(true);
    options.mode(0o600).custom_flags(NOFOLLOW);
    let mut file = options.open(&path).expect("create zone file");
    for page in pages {
        file.write_all(page).expect("write sector");
    }
    file.set_permissions(Permissions::from_mode(0o400))
        .expect("chmod");
    file.sync_all().expect("sync zone file");
    drop(file);
    let dirfile = File::open(dir).expect("open zone dir");
    dirfile.sync_all().expect("sync zone dir");
    let _ = Reader::open(dir, z, &seal).expect("verify written zone");
    seal
}

impl Reader {
    pub fn open(dir: &Path, z: usize, seal: &Seal) -> Result<Self, String> {
        let bytes = seal.count.checked_mul(SECTOR).ok_or("zone size overflow")?;
        let size = u64::try_from(bytes).map_err(|_| "zone size overflow")?;
        let path = dir.join(format!("{z}.bin"));
        let mut options = OpenOptions::new();
        options.read(true).custom_flags(NOFOLLOW);
        let file = options.open(&path).map_err(|e| e.to_string())?;
        let raw = file.metadata().map_err(|e| e.to_string())?;
        check(raw.is_file(), "zone store is not a regular file")?;
        check(raw.len() == size, "zone store size mismatch")?;
        check(raw.mode() & 0o777 == 0o400, "zone store mode is not 0400")?;
        check(raw.nlink() == 1, "zone store has hard-link aliases")?;
        let reader = Self {
            f: file,
            path,
            id: (raw.dev(), raw.ino()),
            size,
            ctime: (raw.ctime(), raw.ctime_nsec()),
            count: seal.count,
            lost: Cell::new(false),
        };
        reader.check_identity()?;
        let mut h = hasher(z, seal.count);
        let mut buffer = vec![0u8; CHUNK];
        let mut at = 0u64;
        while at < size {
            let n = (size - at).min(CHUNK as u64) as usize;
            let read = reader.f.read_exact_at(&mut buffer[..n], at);
            read.map_err(|e| e.to_string())?;
            h.update(&buffer[..n]);
            at += n as u64;
        }
        check(digest_of(h) == seal.digest, "zone digest mismatch")?;
        reader.live()?;
        Ok(reader)
    }

    pub fn read(&self, idx: usize) -> Result<Page, String> {
        self.live()?;
        check(idx < self.count, "sector index outside zone")?;
        let at = (idx as u64) * SECTOR as u64;
        let mut page: Page = [0u8; 512];
        if let Err(e) = self.f.read_exact_at(&mut page, at) {
            self.lost.set(true);
            return Err(e.to_string());
        }
        self.live()?;
        Ok(page)
    }

    pub fn live(&self) -> Result<(), String> {
        if self.lost.get() {
            return Err("reader lost; explicit reopen required".into());
        }
        self.check_identity().inspect_err(|_| self.lost.set(true))
    }

    fn check_identity(&self) -> Result<(), String> {
        for meta in [self.f.metadata(), self.path.symlink_metadata()] {
            let meta = meta.map_err(|e| e.to_string())?;
            let ok = meta.is_file()
                && (meta.dev(), meta.ino()) == self.id
                && meta.len() == self.size
                && meta.nlink() == 1
                && meta.mode() & 0o777 == 0o400
                && (meta.ctime(), meta.ctime_nsec()) == self.ctime;
            check(ok, "lost verified zone store")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    fn corrupt(path: &Path, change: impl FnOnce(&mut Vec<u8>)) {
        let mut bytes = fs::read(path).unwrap();
        change(&mut bytes);
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(path, bytes).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o400)).unwrap();
    }

    #[test]
    fn roundtrip_empty_bounds_and_binding() {
        let dir = tempfile::tempdir().unwrap();
        let pages = [[1u8; 512], [2u8; 512], [3u8; 512]];
        let seal = write(dir.path(), 2, &pages);
        assert_eq!(seal.count, 3);
        let meta = fs::metadata(dir.path().join("2.bin")).unwrap();
        assert_eq!((meta.len(), meta.mode() & 0o777), (1536, 0o400));
        let reader = Reader::open(dir.path(), 2, &seal).unwrap();
        for (i, page) in pages.iter().enumerate() {
            assert_eq!(&reader.read(i).unwrap(), page);
        }
        assert!(reader.read(3).is_err());
        assert!(reader.live().is_ok());
        assert_eq!(reader.read(0).unwrap(), pages[0]);
        write(dir.path(), 3, &pages);
        assert!(Reader::open(dir.path(), 3, &seal).is_err());
        let mut short = seal.clone();
        short.count = 2;
        assert!(Reader::open(dir.path(), 2, &short).is_err());
        let mut flipped = seal.clone();
        flipped.digest[0] ^= 1;
        assert!(Reader::open(dir.path(), 2, &flipped).is_err());
        let empty = write(dir.path(), 15, &[]);
        assert_eq!(empty.count, 0);
        assert_eq!(fs::metadata(dir.path().join("15.bin")).unwrap().len(), 0);
        let none = Reader::open(dir.path(), 15, &empty).unwrap();
        assert!(none.read(0).is_err());
    }

    #[test]
    fn aliases_and_corruption_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let page = [1u8; 512];
        let seal = write(dir.path(), 0, &[page]);
        let path = dir.path().join("0.bin");
        let other = dir.path().join("other");
        fs::rename(&path, &other).unwrap();
        symlink(&other, &path).unwrap();
        assert!(Reader::open(dir.path(), 0, &seal).is_err());
        fs::remove_file(&path).unwrap();
        fs::rename(&other, &path).unwrap();
        let alias = dir.path().join("alias");
        fs::hard_link(&path, &alias).unwrap();
        assert!(Reader::open(dir.path(), 0, &seal).is_err());
        fs::remove_file(&alias).unwrap();
        let reader = Reader::open(dir.path(), 0, &seal).unwrap();
        fs::hard_link(&path, &alias).unwrap();
        assert!(reader.live().is_err());
        fs::remove_file(&alias).unwrap();
        assert!(reader.read(0).is_err());
        let r = Reader::open(dir.path(), 0, &seal).unwrap();
        assert_eq!(r.read(0).unwrap(), page);
        corrupt(&path, |b| *b.last_mut().unwrap() ^= 0xff);
        assert!(Reader::open(dir.path(), 0, &seal).is_err());
        fs::remove_file(&path).unwrap();
        let seal = write(dir.path(), 0, &[page]);
        let reader = Reader::open(dir.path(), 0, &seal).unwrap();
        corrupt(&path, |b| b.push(0));
        assert!(reader.read(0).is_err());
        corrupt(&path, |b| b.truncate(512));
        assert!(reader.live().is_err());
        assert!(reader.read(0).is_err());
        let restored = Reader::open(dir.path(), 0, &seal).unwrap();
        assert_eq!(restored.read(0).unwrap(), page);
    }

    #[test]
    fn lost_mount_restore_and_reopen() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("mnt");
        fs::create_dir(&dir).unwrap();
        let seal = write(&dir, 0, &[[3u8; 512]]);
        let reader = Reader::open(&dir, 0, &seal).unwrap();
        let gone = root.path().join("gone");
        fs::rename(&dir, &gone).unwrap();
        assert!(reader.live().is_err());
        fs::rename(&gone, &dir).unwrap();
        assert!(reader.read(0).is_err());
        let reopened = Reader::open(&dir, 0, &seal).unwrap();
        assert_eq!(reopened.read(0).unwrap(), [3u8; 512]);
    }
}
