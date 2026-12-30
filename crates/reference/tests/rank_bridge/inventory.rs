use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use super::format::{Refusal, Result, Stats};

pub const MANIFEST_SCHEMA: &str = "qoredb-reference/rank-bridge-manifest/v1";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ManifestEntry {
    pub path: String,
    pub length: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: String,
    pub entries: Vec<ManifestEntry>,
}

#[derive(Clone, Debug)]
pub struct PartPin {
    pub root: PathBuf,
    pub manifest: PathBuf,
    pub sha256: String,
}

impl PartPin {
    pub fn with_paths(&self, root: &Path, manifest: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            manifest: manifest.to_path_buf(),
            sha256: self.sha256.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Inventory {
    raw: Vec<u8>,
    entries: BTreeMap<String, ManifestEntry>,
}

impl Inventory {
    pub fn load(pin: &PartPin, stats: &mut Stats) -> Result<Self> {
        stats.probe();
        let raw = fs::read(&pin.manifest)
            .map_err(|_| Refusal::Gap("missing external pinned manifest"))?;
        stats.read(raw.len());
        if sha256_hex(&raw) != pin.sha256 {
            return Err(Refusal::Gap("external manifest digest mismatch"));
        }
        let manifest: Manifest =
            serde_json::from_slice(&raw).map_err(|_| Refusal::Gap("invalid external manifest"))?;
        if manifest.schema != MANIFEST_SCHEMA
            || manifest
                .entries
                .windows(2)
                .any(|pair| pair[0].path >= pair[1].path)
        {
            return Err(Refusal::Gap("invalid external manifest inventory"));
        }
        let mut entries = BTreeMap::new();
        for entry in manifest.entries {
            if !safe_relative(&entry.path)
                || entry.sha256.len() != 64
                || !entry.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
                || entries.insert(entry.path.clone(), entry).is_some()
            {
                return Err(Refusal::Gap("invalid external manifest entry"));
            }
        }
        Ok(Self { raw, entries })
    }

    pub fn read(
        &self,
        root: &Path,
        relative: &str,
        required: bool,
        stats: &mut Stats,
    ) -> Result<Option<Vec<u8>>> {
        stats.probe();
        let Some(entry) = self.entries.get(relative) else {
            if required {
                return Err(Refusal::Gap("required file absent from pinned inventory"));
            }
            return Ok(None);
        };
        let bytes =
            fs::read(root.join(relative)).map_err(|_| Refusal::Gap("missing inventoried file"))?;
        stats.read(bytes.len());
        if bytes.len() as u64 != entry.length || sha256_hex(&bytes) != entry.sha256 {
            return Err(Refusal::Gap("inventoried file length or digest mismatch"));
        }
        Ok(Some(bytes))
    }

    pub fn resident_bytes(&self) -> u64 {
        self.raw.len() as u64
    }

    pub fn entries(&self) -> u64 {
        self.entries.len() as u64
    }
}

pub struct BuiltManifest {
    pub pin: PartPin,
    pub entries: u64,
    pub files: u64,
    pub bytes: u64,
    pub hash_bytes: u64,
}

pub fn build(root: &Path, manifest_path: &Path) -> Result<BuiltManifest> {
    if manifest_path.starts_with(root) {
        return Err(Refusal::Invalid("manifest must be outside the part root"));
    }
    let mut files = BTreeMap::new();
    collect(root, root, &mut files)?;
    let mut entries = Vec::with_capacity(files.len());
    let mut hash_bytes = 0u64;
    for (path, bytes) in files {
        hash_bytes += bytes.len() as u64;
        entries.push(ManifestEntry {
            path,
            length: bytes.len() as u64,
            sha256: sha256_hex(&bytes),
        });
    }
    let manifest = Manifest {
        schema: MANIFEST_SCHEMA.into(),
        entries,
    };
    let raw = serde_json::to_vec(&manifest)
        .map_err(|_| Refusal::Gap("cannot encode external manifest"))?;
    if let Some(parent) = manifest_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(manifest_path, &raw)?;
    Ok(BuiltManifest {
        pin: PartPin {
            root: root.to_path_buf(),
            manifest: manifest_path.to_path_buf(),
            sha256: sha256_hex(&raw),
        },
        entries: manifest.entries.len() as u64,
        files: 1,
        bytes: raw.len() as u64,
        hash_bytes,
    })
}

fn collect(root: &Path, directory: &Path, files: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
    for item in
        fs::read_dir(directory).map_err(|_| Refusal::Gap("missing materialized directory"))?
    {
        let item = item?;
        let path = item.path();
        let kind = item.file_type()?;
        if kind.is_dir() {
            collect(root, &path, files)?;
        } else if kind.is_file() {
            let relative = path
                .strip_prefix(root)
                .map_err(|_| Refusal::Gap("materialized path outside root"))?
                .to_string_lossy()
                .replace('\\', "/");
            if !safe_relative(&relative) {
                return Err(Refusal::Gap("unsafe materialized path"));
            }
            let bytes = fs::read(&path)?;
            files.insert(relative, bytes);
        } else {
            return Err(Refusal::Gap("unsupported materialized file type"));
        }
    }
    Ok(())
}

fn safe_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && Path::new(path)
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}
