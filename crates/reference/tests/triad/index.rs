//! The directory chooses a version, not a physical storage generation.
use super::{
    Address, Entry, bank, fixture,
    history::{FORK, History},
    tape,
};
use qoredb::{BranchVersion, Operation, StoreId, Version, VersionId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{File, Permissions},
    os::unix::fs::{FileExt, PermissionsExt},
    path::Path,
};

pub(super) const PREFIX: usize = 48;
pub(super) const BOUNDARY: u64 = 12;
pub(super) const OLD: u8 = 10;
pub(super) const RECENT: u8 = 11;
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Scope {
    pub main: StoreId,
    pub side: StoreId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub ordinal: usize,
    pub len: usize,
    pub digest: [u8; 32],
    pub version: BranchVersion,
}

fn content(op: &mut Operation) -> &mut String {
    match op {
        Operation::Put { payload } | Operation::Restore { payload } => payload,
        Operation::Delete { reason } => reason,
    }
}

impl Target {
    pub fn hydrate(&self, bytes: &[u8]) -> Result<BranchVersion> {
        if self.len != bytes.len() || self.digest != <[u8; 32]>::from(Sha256::digest(bytes)) {
            return Err("wrong body".into());
        }
        let mut row = self.version.clone();
        *content(&mut row.version.operation) = std::str::from_utf8(bytes)
            .map_err(|_| "invalid text")?
            .to_owned();
        Ok(row)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Root {
    ptr: bank::Pointer,
    pub size: u64,
    pub events: usize,
    pub decisions: usize,
}

impl Root {
    pub fn verify_bytes(&self) -> u64 {
        self.ptr.len
    }
}

fn prepare(h: &History, recent: bool) -> (BTreeMap<Address, Vec<u8>>, Vec<Vec<u8>>, usize) {
    let mut directory = BTreeMap::new();
    let mut data = vec![];
    let mut decisions = 0;
    for (n, parts) in fixture::submissions(h).into_iter().enumerate() {
        if (n >= 22) != recent {
            continue;
        }
        decisions += 1;
        for (slot, (seq, values)) in parts {
            let side = slot >= 128;
            for (key, raw) in values {
                if slot % 128 >= 64 {
                    assert_eq!(seq, n as u64 + 1);
                    assert!(
                        directory
                            .insert(Address::Receipt(side, key), raw.into_bytes())
                            .is_none()
                    );
                    continue;
                }
                let row: BranchVersion = serde_json::from_str(&raw).unwrap();
                let mut v = row.version;
                assert_eq!(v.entity, key);
                assert_eq!(v.id.transaction, seq);
                assert_eq!(seq > BOUNDARY, recent);
                let payload = std::mem::take(content(&mut v.operation)).into_bytes();
                let index = data.len() + if recent { PREFIX } else { 0 };
                let mut header = Vec::new();
                header.extend_from_slice(&(index as u64).to_le_bytes());
                header.extend_from_slice(&(payload.len() as u64).to_le_bytes());
                header.extend_from_slice(&Sha256::digest(&payload));
                header.extend(serde_json::to_vec(&v).unwrap());
                data.push(payload);
                assert!(
                    directory
                        .insert(Address::Version(side, key, seq), header)
                        .is_none()
                );
            }
        }
    }
    assert_eq!(
        (data.len(), decisions),
        if recent { (85, 30) } else { (PREFIX, 22) }
    );
    (directory, data, decisions)
}

fn layer(
    path: &Path,
    entries: BTreeMap<Address, Vec<u8>>,
    events: usize,
    decisions: usize,
) -> Root {
    let mut builder = bank::Builder::create(path);
    let rows = entries
        .into_iter()
        .map(|(address, raw)| (address, builder.body(&raw)))
        .collect();
    let ptr = builder.finish(rows);
    let file = File::open(path).unwrap();
    file.set_permissions(Permissions::from_mode(0o400)).unwrap();
    file.sync_all().unwrap();
    let size = file.metadata().unwrap().len();
    Root {
        ptr,
        size,
        events,
        decisions,
    }
}

pub(super) fn omit_winner(h: &History, dir: &Path, key: &str) -> Root {
    let (mut entries, bodies, decisions) = prepare(h, true);
    entries
        .remove(&Address::Version(false, key.into(), 27))
        .unwrap();
    // Keep every receipt, body and declared count; only the index lies.
    layer(
        &dir.join("incomplete.idx"),
        entries,
        bodies.len(),
        decisions,
    )
}

pub(super) fn build(h: &History, dir: &Path, recent: bool) -> (Root, tape::Seal, usize) {
    let (entries, bodies, decisions) = prepare(h, recent);
    let path = dir.join(if recent { "tail.idx" } else { "base.idx" });
    let root = layer(&path, entries, bodies.len(), decisions);
    let role = if recent { RECENT } else { OLD };
    let seal = tape::write(
        &dir.join(if recent { "tail.hot" } else { "base.hot" }),
        h.main.store_id.0,
        role,
        &bodies,
    )
    .unwrap();
    let payload = bodies.iter().map(Vec::len).sum();
    (root, seal, payload)
}

#[derive(Default, Serialize)]
pub(super) struct Lookups {
    pub paths: usize,
    pub loads: usize,
    pub bytes: usize,
    pub file_bytes: usize,
    pub peak_path: usize,
}

struct Layer {
    file: tape::Pinned,
    ptr: bank::Pointer,
}

impl Layer {
    fn open(path: &Path, root: &Root) -> Result<Self> {
        let file = tape::Pinned::open(path, root.size)?;
        let ptr = &root.ptr;
        if ptr.len > 1 << 20 || ptr.offset.checked_add(ptr.len) != Some(root.size) {
            return Err("invalid root extent".into());
        }
        let mut bytes = vec![0; ptr.len as usize];
        file.file
            .read_exact_at(&mut bytes, ptr.offset)
            .map_err(|e| e.to_string())?;
        if qoredb_goals::canonical::sha256_hex(&bytes) != ptr.sha256_hex {
            return Err("unselected root".into());
        }
        file.check_live()?;
        Ok(Self {
            file,
            ptr: root.ptr.clone(),
        })
    }

    fn lookup(&self, key: Address, work: &mut Lookups) -> Result<Option<(Address, Vec<u8>)>> {
        let select = |leaf: &Address, p: &Entry| {
            let hit = match (&key, leaf) {
                (Address::Version(s, k, t), Address::Version(a, b, u)) => {
                    s == a && k == b && u <= t
                }
                _ => &key == leaf,
            };
            if hit { vec![p.clone()] } else { vec![] }
        };
        let wire = bank::answer(&self.file.file, &self.ptr, &key, select)?;
        let (leaf, mut bodies) = bank::check(&self.ptr, &key, &wire, select)?;
        self.file.check_live()?;
        let frames = bank::frame_count(&wire);
        work.paths += 1;
        work.loads += frames;
        work.file_bytes += wire.len() - 4 * frames;
        work.bytes += wire.len();
        work.peak_path = work.peak_path.max(wire.len());
        match (leaf, bodies.len()) {
            (_, 0) => Ok(None),
            (Some((address, _)), 1) => Ok(Some((address, bodies.pop().unwrap()))),
            _ => Err("bad directory result".into()),
        }
    }
}

pub(super) struct Directory {
    base: Layer,
    tail: Option<Layer>,
    pub scope: Scope,
}

impl Directory {
    pub fn check_live(&self) -> Result<()> {
        self.base.file.check_live()?;
        if let Some(tail) = &self.tail {
            tail.file.check_live()?;
        }
        Ok(())
    }
    pub fn open(dir: &Path, base: &Root, tail: Option<&Root>, scope: Scope) -> Result<Self> {
        Ok(Self {
            base: Layer::open(&dir.join("base.idx"), base)?,
            tail: tail
                .map(|r| Layer::open(&dir.join("tail.idx"), r))
                .transpose()?,
            scope,
        })
    }

    fn version(
        &self,
        private: bool,
        key: &str,
        at: u64,
        w: &mut Lookups,
    ) -> Result<Option<Target>> {
        let query = Address::Version(private, key.into(), at);
        let mut found = None;
        if at > BOUNDARY
            && let Some(tail) = &self.tail
        {
            found = tail.lookup(query.clone(), w)?;
        }
        if found.is_none() {
            found = self.base.lookup(query, w)?;
        }
        let Some((address, raw)) = found else {
            return Ok(None);
        };
        let Address::Version(_, _, pos) = address else {
            return Err("not a version".into());
        };
        if raw.len() < 48 {
            return Err("short ref".into());
        }
        let ordinal = u64::from_le_bytes(raw[..8].try_into().unwrap()) as usize;
        let len = u64::from_le_bytes(raw[8..16].try_into().unwrap()) as usize;
        let digest = raw[16..48].try_into().unwrap();
        let mut v: Version = serde_json::from_slice(&raw[48..]).map_err(|e| e.to_string())?;
        if v.entity != key
            || v.id.transaction != pos
            || (ordinal < PREFIX) != (pos <= BOUNDARY)
            || (private && pos <= FORK)
            || !content(&mut v.operation).is_empty()
        {
            return Err("misdirected reference".into());
        }
        let label = |id: VersionId| {
            if private && id.transaction > FORK {
                "side".into()
            } else {
                "main".into()
            }
        };
        let version = BranchVersion {
            origin: label(v.id),
            origin_id: if private {
                self.scope.side
            } else {
                self.scope.main
            },
            predecessor_origin: v.predecessor.map(label),
            prior_live_origin: v.prior_live.map(label),
            version: v,
        };
        Ok(Some(Target {
            ordinal,
            len,
            digest,
            version,
        }))
    }

    pub fn resolve(
        &self,
        side: bool,
        key: &str,
        at: u64,
        w: &mut Lookups,
    ) -> Result<Option<Target>> {
        let head = if self.tail.is_none() {
            BOUNDARY
        } else if side {
            20
        } else {
            32
        };
        if at > head {
            return Err("uncovered cut".into());
        }
        if side
            && at > FORK
            && let Some(v) = self.version(true, key, at, w)?
        {
            return Ok(Some(v));
        }
        self.version(false, key, if side { at.min(FORK) } else { at }, w)
    }

    pub fn receipt(
        &self,
        side: bool,
        id: &str,
        w: &mut Lookups,
    ) -> Result<Option<fixture::Decision>> {
        let request = Address::Receipt(side, id.to_owned());
        let earlier = self.base.lookup(request.clone(), w)?;
        let later = match &self.tail {
            Some(t) => t.lookup(request, w)?,
            None => None,
        };
        if earlier.is_some() && later.is_some() {
            return Err("duplicate decision".into());
        }
        earlier
            .or(later)
            .map(|(_, bytes)| serde_json::from_slice(&bytes).map_err(|e| e.to_string()))
            .transpose()
    }
}
