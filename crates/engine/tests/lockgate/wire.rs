use qoredb::{Cut, StoreId};
use rustix::fs::{FlockOperation, flock};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub type Refusal = &'static str;
pub const SELECTOR_SCHEMA: &str = "qoredb-labs/lockgate-selector/v1";
pub const POINTER_SCHEMA: &str = "qoredb-labs/lockgate-pointer/v1";
pub const MAX_FILE_BYTES: u64 = 65_536;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub store_id: StoreId,
    pub generation: u64,
    pub cut: Cut,
    pub package_sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateFile {
    pub schema: String,
    pub store_id: StoreId,
    pub generation: u64,
    pub cut: Cut,
    pub package_sha256: String,
}

impl StateFile {
    pub fn named(binding: &Binding, schema: &str) -> Self {
        Self {
            schema: schema.into(),
            store_id: binding.store_id,
            generation: binding.generation,
            cut: binding.cut,
            package_sha256: binding.package_sha256.clone(),
        }
    }
    pub fn binding(&self) -> Binding {
        Binding {
            store_id: self.store_id,
            generation: self.generation,
            cut: self.cut,
            package_sha256: self.package_sha256.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Costs {
    pub publication_bytes: u64,
    pub file_syncs: u64,
    pub dir_syncs: u64,
    pub readback_bytes: u64,
    pub locks: u64,
    pub verifications: u64,
    pub verified_bytes: u64,
    pub restores: u64,
    pub restored_bytes: u64,
    pub retirements: u64,
    pub writer_refusals: u64,
}

impl Costs {
    pub fn add(&mut self, other: &Costs) {
        self.publication_bytes += other.publication_bytes;
        self.file_syncs += other.file_syncs;
        self.dir_syncs += other.dir_syncs;
        self.readback_bytes += other.readback_bytes;
        self.locks += other.locks;
        self.verifications += other.verifications;
        self.verified_bytes += other.verified_bytes;
        self.restores += other.restores;
        self.restored_bytes += other.restored_bytes;
        self.retirements += other.retirements;
        self.writer_refusals += other.writer_refusals;
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(&mut text, "{byte:02x}").unwrap();
    }
    text
}

pub fn digest_json<T: Serialize>(value: &T) -> String {
    sha256_hex(&serde_json::to_vec(value).unwrap())
}

fn valid_hex64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn state_file(binding: &Binding, schema: &str) -> StateFile {
    StateFile::named(binding, schema)
}

pub fn validate_file(file: &StateFile, schema: &str) -> Result<Binding, Refusal> {
    if file.schema != schema {
        return Err("schema");
    }
    if file.store_id != file.cut.store_id {
        return Err("mixed");
    }
    if !valid_hex64(&file.package_sha256) {
        return Err("digest");
    }
    Ok(file.binding())
}

pub fn select_binding(selector: &Binding, candidate: &Binding) -> Result<(), Refusal> {
    if candidate.store_id != selector.store_id
        || candidate.cut.store_id != selector.store_id
        || candidate.cut != selector.cut
    {
        return Err("mixed");
    }
    if candidate.generation < selector.generation {
        return Err("stale");
    }
    if candidate.generation > selector.generation {
        return Err("future");
    }
    if candidate.package_sha256 != selector.package_sha256 {
        return Err("digest");
    }
    Ok(())
}

pub fn load_binding(path: &Path, schema: &str) -> Result<Binding, Refusal> {
    let file = File::open(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            "missing"
        } else {
            "decode"
        }
    })?;
    let mut raw = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut raw)
        .map_err(|_| "decode")?;
    if raw.len() as u64 > MAX_FILE_BYTES {
        return Err("capacity");
    }
    let record: StateFile = serde_json::from_slice(&raw).map_err(|_| "decode")?;
    validate_file(&record, schema)
}

pub fn read_optional_binding(path: &Path, schema: &str) -> Result<Option<Binding>, Refusal> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(Some(load_binding(path, schema)?)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("decode"),
    }
}

pub fn sync_dir(path: &Path) {
    File::open(path).unwrap().sync_all().unwrap();
}

pub fn write_and_sync(target: &Path, tmp: &Path, dir: &Path, bytes: &[u8], costs: &mut Costs) {
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(tmp)
        .unwrap();
    file.write_all(bytes).unwrap();
    costs.publication_bytes += bytes.len() as u64;
    file.sync_all().unwrap();
    costs.file_syncs += 1;
    drop(file);
    fs::rename(tmp, target).unwrap();
    sync_dir(dir);
    costs.dir_syncs += 1;
    assert_eq!(fs::read(target).unwrap(), bytes);
    costs.readback_bytes += bytes.len() as u64;
}

pub fn lock_file(path: &Path, exclusive: bool) -> Result<File, Refusal> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| "io")?;
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .map_err(|_| "io")?;
    let operation = if exclusive {
        FlockOperation::NonBlockingLockExclusive
    } else {
        FlockOperation::NonBlockingLockShared
    };
    flock(&file, operation).map_err(|error| {
        if error == rustix::io::Errno::WOULDBLOCK {
            "busy"
        } else {
            "io"
        }
    })?;
    Ok(file)
}

pub fn package_path(root: &Path, generation: u64) -> PathBuf {
    root.join("packages").join(format!("package-{generation}"))
}

pub fn selector_path(root: &Path) -> PathBuf {
    root.join("selector").join("selection.json")
}

pub fn pointer_path(root: &Path) -> PathBuf {
    root.join("local").join("pointer.json")
}

pub fn lease_path(root: &Path, generation: u64) -> PathBuf {
    root.join("leases").join(format!("gen-{generation}.lock"))
}

pub fn writer_lock_path(root: &Path) -> PathBuf {
    root.join("state").join("writer.lock")
}
