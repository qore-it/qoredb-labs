//! Shared by the opt-in release stages. No default store or default directory.
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub const COUNT: u64 = 25_000;
pub const BYTES: u64 = 100_000_000_000;
const LIMIT: u64 = 450_000_000_000;
const RESERVE: u128 = 512_000_000_000;

pub fn directory() -> PathBuf {
    if cfg!(debug_assertions) {
        panic!("the 100 GB screen requires release mode");
    }
    let root = PathBuf::from(std::env::var_os("QOREDB_BREAKWATER_DIR").expect("new scratch root"));
    assert_eq!(root.canonicalize().unwrap(), root);
    let metadata = root.symlink_metadata().unwrap();
    assert!(metadata.is_dir());
    assert_eq!(metadata.uid(), rustix::process::getuid().as_raw());
    assert_eq!(metadata.mode() & 0o777, 0o700);
    assert!(
        root.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("qoredb-breakwater.")
    );
    check_space(&root);
    root
}

fn size(path: &Path) -> u64 {
    let meta = path.symlink_metadata().unwrap();
    if meta.is_file() {
        assert_eq!(meta.nlink(), 1);
        meta.len()
    } else {
        assert!(meta.is_dir());
        fs::read_dir(path)
            .unwrap()
            .map(|entry| size(&entry.unwrap().path()))
            .sum()
    }
}

pub fn check_space(path: &Path) -> u64 {
    let stats = rustix::fs::statvfs(path).unwrap();
    let free = u128::from(stats.f_bavail) * u128::from(stats.f_frsize);
    let generated = size(path);
    assert!(generated <= LIMIT, "scratch cap: {generated}");
    assert!(
        free >= RESERVE + u128::from(LIMIT - generated),
        "low free space: {free}"
    );
    if generated == 0 {
        assert!(free >= 1_000_000_000_000);
    }
    generated
}

pub fn record(path: &Path, name: &str, value: &serde_json::Value) {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path.join(name))
        .unwrap();
    writeln!(file, "{value}").unwrap();
    file.sync_all().unwrap();
    fs::File::open(path).unwrap().sync_all().unwrap();
}

pub fn load(path: &Path, name: &str) -> serde_json::Value {
    let file = path.join(name);
    assert!(file.symlink_metadata().unwrap().is_file());
    assert!(file.metadata().unwrap().len() < 8192);
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}
