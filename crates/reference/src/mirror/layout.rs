//! Durable row layout and position helpers for [`Mirror`].

use qoredb::{
    CommitRequest, CompressionPolicy, Cut, Mutation, Operation, Receipt, Selector, StoreOptions,
    Version,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::{Mirror, RootState, SlotMeta};
use crate::Result;

pub(super) const OPTIONS: StoreOptions = StoreOptions {
    cache_bytes: 8 * 1024 * 1024,
};
pub(super) const PROJECTION: &str = "projection";
pub(super) const ROOT: &str = "b/root";
pub(super) const POSITION: &str = "b/position";
pub(super) const MAX_MUTATIONS: usize = 256;

pub(super) fn storage<T>(answer: qoredb::Result<T>) -> Result<T> {
    answer.map_err(|error| error.to_string())
}

pub(super) fn encode<T: Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|error| format!("encode mirror row: {error}"))
}

pub(super) fn parse<T: DeserializeOwned>(raw: &str) -> Result<T> {
    serde_json::from_str(raw).map_err(|error| format!("invalid mirror row: {error}"))
}

fn put(entity: String, payload: String) -> Mutation {
    Mutation {
        entity,
        event_time: None,
        operation: Operation::Put { payload },
    }
}

pub(super) fn row<T: Serialize>(entity: String, value: &T) -> Result<Mutation> {
    Ok(put(entity, encode(value)?))
}

/// Format one places even keys on the even unit; format two splits the key
/// range. The entity's first byte selects the physical unit.
pub(super) fn key_entity(format: u8, branch: u32, key: u8) -> String {
    let even = match format {
        1 => key.is_multiple_of(2),
        _ => key < 16,
    };
    let prefix = if even { 'b' } else { 'a' };
    format!("{prefix}/k/{branch}/{key}")
}

pub(super) fn meta_entity(prefix: char, branch: u32, local: u64) -> String {
    format!("{prefix}/m/{branch}/{local:020}")
}

pub(super) fn keys_entity(branch: u32) -> String {
    format!("b/keys/{branch}")
}

pub(super) fn local_cut(mirror: &Mirror, sequence: u64) -> Result<Cut> {
    let info = storage(mirror.store.info())?;
    if sequence > info.head {
        return Err("local cut is beyond the mirror".into());
    }
    Ok(Cut {
        store_id: info.store_id,
        sequence,
    })
}

// Preserve unsigned feed ordering in the store's signed temporal index.
pub(super) fn source_time(position: u64) -> i64 {
    (position ^ (1u64 << 63)) as i64
}

pub(super) fn source_cut(mirror: &Mirror, through: u64) -> Result<u64> {
    let covered = mirror.views[mirror.current].local;
    if covered == 0 {
        return Ok(0);
    }
    let at = local_cut(mirror, covered)?;
    let Some(v) = storage(mirror.store.point(
        at,
        POSITION,
        Selector::EventTime(source_time(through)),
    ))?
    else {
        return Ok(0);
    };
    let (pos, local): (u64, u64) = parse(payload(&v)?)?;
    if v.id.transaction != local || pos > through || v.event_time != Some(source_time(pos)) {
        return Err("invalid source-position translation".into());
    }
    Ok(local)
}

pub(super) fn head(mirror: &Mirror) -> Result<u64> {
    Ok(storage(mirror.store.info())?.head)
}

pub(super) fn payload(version: &Version) -> Result<&str> {
    match &version.operation {
        Operation::Put { payload } => Ok(payload),
        _ => Err("mirror row is not a put".into()),
    }
}

pub(super) fn commit(
    mirror: &mut Mirror,
    local: u64,
    mutations: Vec<Mutation>,
    policy: &dyn CompressionPolicy,
) -> Result<Receipt> {
    let request = CommitRequest {
        request_id: format!("mirror/{local}"),
        mutations,
    };
    let receipt = match storage(mirror.store.commit_with_policy(&request, policy)) {
        Ok(receipt) => receipt,
        Err(error) => {
            mirror.broken = Some(error.clone());
            return Err(error);
        }
    };
    if receipt.sequence != local || receipt.events == 0 {
        return Err("mirror commit published an impossible position".into());
    }
    let writes = mirror.counters.writes.get();
    mirror.counters.writes.set(writes + 1);
    Ok(receipt)
}

pub(super) fn genesis(mirror: &mut Mirror, policy: &dyn CompressionPolicy) -> Result<()> {
    let root = RootState {
        version: super::FORMAT_VERSION,
        format: mirror.format,
        branch: mirror.branch,
        actor: mirror.actor,
        views: Vec::new(),
        current: 0,
        deliveries: 0,
        pack_cursor: 1,
        move_cursor: 1,
        audit_cursor: 0,
        packs: 0,
        moves: 0,
        audited: 0,
        writes: 0,
    };
    let local = 1;
    let slot = |unit: u8| SlotMeta {
        local,
        unit,
        position: 0,
        branch: mirror.branch,
        request: 0,
        docs: Vec::new(),
    };
    let mutations = vec![
        row(ROOT.into(), &root)?,
        row(keys_entity(mirror.branch), &Vec::<u8>::new())?,
        row(meta_entity('b', mirror.branch, local), &slot(0))?,
        row(meta_entity('a', mirror.branch, local), &slot(1))?,
    ];
    commit(mirror, local, mutations, policy)?;
    Ok(())
}

pub(super) fn read_slot(mirror: &Mirror, prefix: char, local: u64) -> Result<Option<SlotMeta>> {
    let cut = local_cut(mirror, local)?;
    let entity = meta_entity(prefix, mirror.branch, local);
    let Some(version) = storage(mirror.store.point(cut, &entity, Selector::Latest))? else {
        return Ok(None);
    };
    Ok(Some(parse(payload(&version)?)?))
}
