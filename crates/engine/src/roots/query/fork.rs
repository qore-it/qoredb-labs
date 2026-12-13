use std::path::Path;

use serde::{Deserialize, Serialize};

use super::super::*;

const FORK_META: &str = "roots/fork/meta";
const FORK_WRITE: &str = "roots/fork/write";

#[derive(Clone, Serialize, Deserialize)]
struct Meta {
    base: Pin,
    owner: u32,
    restricted: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Private {
    id: u32,
    put: Put,
}

/// One durable private child over an immutable pinned base. Never the parent.
pub struct Fork {
    store: Store,
    base: Pin,
    owner: u32,
    restricted: Option<u8>,
    write: Option<Private>,
}

impl std::fmt::Debug for Fork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fork")
            .field("base", &self.base)
            .field("owner", &self.owner)
            .field("restricted", &self.restricted)
            .field("written", &self.write.is_some())
            .finish_non_exhaustive()
    }
}

fn rebase(reader: &Reader, base: &Pin) -> Result<Pin> {
    if base.domain != reader.domain {
        return Err(Failure::Invalid);
    }
    let pin = reader.pin(base.through)?;
    if pin.commitment != base.commitment {
        return Err(Failure::Stale);
    }
    Ok(pin)
}

fn latest_put(store: &Store, entity: &str) -> Result<Option<String>> {
    let cut = store.pin(None)?;
    let Some(version) = store.point(cut, entity, Selector::Latest)? else {
        return Ok(None);
    };
    match version.operation {
        Operation::Put { payload } => Ok(Some(payload)),
        _ => Err(Failure::Corrupt),
    }
}

fn read_meta(store: &Store) -> Result<Meta> {
    let payload = latest_put(store, FORK_META)?.ok_or(Failure::Corrupt)?;
    decode(payload.as_bytes())
}

fn read_write(store: &Store) -> Result<Option<Private>> {
    latest_put(store, FORK_WRITE)?
        .map(|payload| decode(payload.as_bytes()))
        .transpose()
}

fn store_put(store: &mut Store, entity: &str, request: &str, payload: String) -> Result<()> {
    store.commit(&CommitRequest {
        request_id: request.to_owned(),
        mutations: vec![Mutation {
            entity: entity.to_owned(),
            event_time: None,
            operation: Operation::Put { payload },
        }],
    })?;
    Ok(())
}

fn stored<T: Serialize>(value: &T) -> Result<String> {
    String::from_utf8(encode(value)?).map_err(|_| Failure::Corrupt)
}

impl Fork {
    pub fn create(path: &Path, reader: &Reader, base: &Pin, owner: u32) -> Result<Self> {
        if base.domain != reader.domain {
            return Err(Failure::Invalid);
        }
        if base.policy != reader.policy {
            return Err(Failure::Stale);
        }
        let base = rebase(reader, base)?;
        let store = Store::create_with_recovery(path, OPTIONS, RecoveryMode::AllocatorSnapshot)?;
        let mut fork = Self {
            store,
            base,
            owner,
            restricted: reader.erased,
            write: None,
        };
        let meta = Meta {
            base: fork.base.clone(),
            owner,
            restricted: fork.restricted,
        };
        store_put(
            &mut fork.store,
            FORK_META,
            "roots/fork/meta",
            stored(&meta)?,
        )?;
        Ok(fork)
    }

    pub fn open(path: &Path, reader: &Reader) -> Result<Self> {
        let store = Store::open_without_full_repair(path, OPTIONS)?;
        let meta = read_meta(&store)?;
        let base = rebase(reader, &meta.base)?;
        if meta.restricted != reader.erased || meta.base.policy != base.policy {
            return Err(Failure::Stale);
        }
        let write = read_write(&store)?;
        Ok(Self {
            store,
            base,
            owner: meta.owner,
            restricted: reader.erased,
            write,
        })
    }

    /// One private write per fork, idempotent only for its exact id and value.
    pub fn write(&mut self, actor: u32, id: u32, value: &Put) -> Result<()> {
        if actor != self.owner {
            return Err(Failure::Denied);
        }
        if id == 0 || value.value.is_empty() || value.value.len() > 4096 {
            return Err(Failure::Invalid);
        }
        if self.write.is_none() {
            self.write = read_write(&self.store)?;
        }
        if let Some(existing) = &self.write {
            return if existing.id == id && existing.put == *value {
                Ok(())
            } else {
                Err(Failure::Mismatch)
            };
        }
        if self.restricted == Some(value.key) {
            return Err(Failure::Denied);
        }
        let private = Private {
            id,
            put: value.clone(),
        };
        store_put(
            &mut self.store,
            FORK_WRITE,
            &format!("roots/fork/write/{id}"),
            stored(&private)?,
        )?;
        self.write = Some(private);
        Ok(())
    }

    /// Revalidates the base under the current policy, then overlays the child.
    pub fn point(&self, reader: &mut Reader, actor: u32, key: u8) -> Result<Option<Document>> {
        if actor != self.owner {
            return Err(Failure::Denied);
        }
        let base = reader.pin(self.base.through)?;
        if self.base.domain != reader.domain || base.commitment != self.base.commitment {
            return Err(Failure::Stale);
        }
        if let Some(private) = &self.write
            && private.put.key == key
        {
            let slot = reader.through().checked_add(1).ok_or(Failure::Limit)?;
            let text = if reader.erased == Some(key) {
                None
            } else {
                Some(private.put.value.clone())
            };
            return Ok(Some(Document {
                slot,
                ordinal: 0,
                key,
                time: private.put.time,
                text,
            }));
        }
        reader.point(&base, key, None)
    }
}
