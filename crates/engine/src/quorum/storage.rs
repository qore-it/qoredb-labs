use super::{Config, Design, Failure, Head, Path, Replica, Result, codec::Bodies, replica};
use crate::backup::{self, BackupOptions};
use crate::handoff::branches::BranchStore;
use crate::handoff::owner::{Call as StorageCall, Owner, Refusal, Response as StorageReply};
use crate::handoff::{Node, Transport};
use crate::{RecoveryMode, Store, StoreId, StoreOptions};
use std::fs::{self, File};
use std::sync::{Arc, Mutex};

pub(super) const OPTIONS: StoreOptions = StoreOptions {
    cache_bytes: 1024 * 1024,
};
const COPY: BackupOptions = BackupOptions {
    max_bytes: 256 * 1024 * 1024,
};

#[derive(Clone)]
pub(super) struct Local(Arc<[Mutex<Owner>; 2]>);
impl Local {
    pub(super) fn stage_checked(
        &self,
        lane: usize,
        objects: &[String],
        index: Option<&str>,
    ) -> Result<u64> {
        let mut owner = self.0[lane].lock().map_err(|_| Failure::Unavailable)?;
        let wrote = if let Some(image) = index {
            owner.put_indexed(objects, image)
        } else if !objects.is_empty() {
            owner.put_run(objects)
        } else {
            return Ok(0);
        }
        .map_err(|_| Failure::Unavailable)?;
        let mut bytes = 0;
        for value in objects.iter().map(String::as_str).chain(index) {
            let key = crate::handoff::owner::digest(value);
            let stored = owner
                .handle(StorageCall::Get { key })
                .map_err(|_| Failure::Corrupt)?;
            if value != stored {
                return Err(Failure::Corrupt);
            }
            if wrote {
                bytes += stored.len() as u64;
            }
        }
        Ok(bytes)
    }
    pub(super) fn stage_run(
        &self,
        lane: usize,
        objects: &[String],
    ) -> std::result::Result<bool, crate::handoff::Fault> {
        self.0[lane]
            .lock()
            .map_err(|_| crate::handoff::Fault::Unavailable)?
            .put_run(objects)
            .map_err(crate::handoff::Fault::from)
    }

    pub(super) fn volumes(&self) -> Result<[StoreId; 2]> {
        let id = |node| {
            let reply = self
                .exchange(node, StorageCall::Info)
                .map_err(|_| Failure::Unavailable)?;
            let info: crate::StoreInfo =
                serde_json::from_str(&reply).map_err(|_| Failure::Corrupt)?;
            Ok::<_, Failure>(info.store_id)
        };
        Ok([id(Node::A)?, id(Node::B)?])
    }

    fn create(dir: &Path) -> Result<Self> {
        let create = |name| {
            Owner::create(&dir.join(name))
                .map(Mutex::new)
                .map_err(|_| Failure::Unavailable)
        };
        Ok(Self(Arc::new([create("a")?, create("b")?])))
    }
    pub(super) fn open(dir: &Path) -> Result<Self> {
        let open = |name| {
            Owner::open(&dir.join(name))
                .map(Mutex::new)
                .map_err(|_| Failure::Unavailable)
        };
        Ok(Self(Arc::new([open("a")?, open("b")?])))
    }
}
impl Transport for Local {
    fn exchange(&self, node: Node, call: StorageCall) -> StorageReply {
        self.0[usize::from(node == Node::B)]
            .lock()
            .map_err(|_| Refusal::Unavailable)?
            .handle(call)
    }
}

fn fresh(path: &Path) -> Result<()> {
    fs::create_dir(path).map_err(|_| Failure::Unavailable)?;
    let parent = path.parent().ok_or(Failure::Invalid)?;
    File::open(parent)
        .and_then(|file| file.sync_all())
        .map_err(|_| Failure::Unavailable)
}

/// Initialize three empty, distinct voters from one zero-history domain image.
pub fn bootstrap(root: &Path, design: Design, placement: [u8; 3]) -> Result<Config> {
    initialize(root, design, placement, None)
}

pub(super) fn initialize(
    root: &Path,
    design: Design,
    placement: [u8; 3],
    spare: Option<super::live::Layout>,
) -> Result<Config> {
    let mut config = Config {
        domain: StoreId([0; 16]),
        design,
        generation: 1,
        placement,
    };
    config.check()?;
    fresh(root)?;
    let image = root.join("genesis");
    for member in 0..3 + u8::from(spare.is_some()) {
        let path = if member == 3 {
            root.join("learner")
        } else {
            root.join(member.to_string())
        };
        fresh(&path)?;
        let data = path.join("data");
        fresh(&data)?;
        let local = Local::create(&data)?;
        let volumes = spare.map(|_| local.volumes()).transpose()?;
        let catalog = path.join("view");
        if member == 0 {
            let view = BranchStore::new_replica(&catalog, local)?;
            config.domain = view.catalog_info()?.store_id;
            drop(view);
            backup::backup(&catalog, &image, COPY)?;
        } else {
            drop(local);
            let restored = backup::restore(&image, &catalog, COPY)?;
            if restored.store.store_id != config.domain {
                return Err(Failure::Corrupt);
            }
        }
        Bodies::create(&data, design)?;
        let mut ledger = Store::create_with_recovery(
            path.join("ledger"),
            OPTIONS,
            RecoveryMode::AllocatorSnapshot,
        )?;
        let bands = if member == 3 && spare == Some(super::live::Layout::Striped) {
            Some(Box::new(super::bands::Bands::create(&path)?))
        } else {
            None
        };
        let body_log = if spare == Some(super::live::Layout::Protected) {
            Some(super::protected::Protected::create(&path)?)
        } else {
            None
        };
        replica::start(&mut ledger, config, member, volumes, bands, body_log)?;
    }
    fs::remove_dir_all(&image).map_err(|_| Failure::Unavailable)?;
    Ok(config)
}

#[derive(Debug, serde::Serialize)]
pub struct Replacement {
    pub config: Config,
    pub head: Head,
    pub bytes: u64,
    pub stores: usize,
}

/// Offline only. The operator must quiesce both survivors and irrevocably
/// remove the lost member before switching to the returned generation.
pub fn replace(
    config: Config,
    source: [(u8, &Path); 2],
    lost: u8,
    target: &Path,
    packages: &Path,
) -> Result<Replacement> {
    let [(left, a), (right, b)] = source;
    if lost >= 3 || left == right || left == lost || right == lost {
        return Err(Failure::Invalid);
    }
    let donor = Replica::open(a, config, left)?;
    let other = Replica::open(b, config, right)?;
    let head = donor.state.head.clone();
    if donor.state.term == 0
        || donor.state.sealed()
        || other.state.sealed()
        || donor.state.term != other.state.term
        || donor.state.accepted.is_some()
        || other.state.accepted.is_some()
        || head != other.state.head
    {
        return Err(Failure::Unknown);
    }
    let next = Config {
        generation: config.generation.checked_add(1).ok_or(Failure::Limit)?,
        ..config
    };
    let striped = donor.state.bands.is_some();
    let protected = donor.state.body_log.is_some();
    let selected = donor
        .state
        .catalog
        .as_ref()
        .map(|c| format!("view-{}", c.id));
    drop(donor);
    fresh(target)?;
    fresh(&target.join("data"))?;
    fresh(packages)?;
    let mut stores = vec![
        "ledger",
        selected.as_deref().unwrap_or("view"),
        "data/a",
        "data/b",
    ];
    if config.design != Design::Complete {
        stores.extend(["data/l", "data/r"]);
    }
    if striped {
        stores.extend(["data/x", "data/y"]);
    }
    if protected {
        stores.push("batch");
    }
    let mut bytes = 0u64;
    for (i, name) in stores.iter().enumerate() {
        let package = packages.join(i.to_string());
        let saved = backup::backup(&a.join(name), &package, COPY)?;
        if backup::verify(&package, COPY)? != saved
            || backup::restore(&package, &target.join(name), COPY)? != saved
        {
            return Err(Failure::Corrupt);
        }
        bytes = bytes
            .checked_add(saved.physical_bytes)
            .ok_or(Failure::Limit)?;
    }
    let mut learner = Replica::open(target, config, left)?;
    let mut donor = Replica::open(a, config, left)?;
    let mut other = other;
    if learner.state != donor.state
        || donor.state.head != head
        || donor.state.accepted.is_some()
        || donor.state.term != other.state.term
    {
        return Err(Failure::Corrupt);
    }
    learner.enrol(next, lost)?;
    donor.enrol(next, left)?;
    other.enrol(next, right)?;
    Ok(Replacement {
        config: next,
        head,
        bytes,
        stores: stores.len(),
    })
}
