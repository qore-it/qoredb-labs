use redb::{ReadTransaction, ReadableDatabase, TableDefinition, WriteTransaction};

use crate::error::StorageResult;
use crate::{Error, RecoveryMode, Result, StoreId, StoreInfo};

pub(crate) mod time;

pub(crate) const METADATA: TableDefinition<u8, &[u8]> = TableDefinition::new("qoredb.metadata");
pub(crate) const FRAMES: TableDefinition<u64, &[u8]> = TableDefinition::new("qoredb.frames");
pub(crate) const REQUESTS: TableDefinition<&str, (u64, [u8; 32], u16)> =
    TableDefinition::new("qoredb.requests");
pub(crate) type EntityRow = (u64, u64, u16, u64, u16);
pub(crate) const ENTITIES: TableDefinition<&str, EntityRow> =
    TableDefinition::new("qoredb.entities");
pub(crate) const HISTORY: TableDefinition<(&str, u64), u16> =
    TableDefinition::new("qoredb.history");
pub(crate) const TIME: TableDefinition<(&str, i64, u64), u16> =
    TableDefinition::new("qoredb.event_time");

const HEADER: &[u8] = b"QOREDB01";
const KEY: u8 = 0;
pub(crate) const LAYOUT_KEY: u8 = 1;
pub(crate) const TEXT_KEY: u8 = 2;
pub(crate) const GUARDED_KEY: u8 = 3;
pub(crate) const SUBSCRIPTIONS_KEY: u8 = 4;
pub(crate) const BRANCH_KEY: u8 = 5;
const TIMED_KEY: u8 = 6;
pub(crate) const TWO_UNIT_LAYOUT: &[u8] = b"two-unit/v1";
const META_BYTES: usize = 57;

pub(crate) fn initialize(
    tx: WriteTransaction,
    store_id: StoreId,
    recovery_mode: RecoveryMode,
    two_unit: bool,
) -> Result<()> {
    tx.open_table(FRAMES).storage()?;
    tx.open_table(REQUESTS).storage()?;
    tx.open_table(ENTITIES).storage()?;
    tx.open_table(HISTORY).storage()?;
    tx.open_table(TIME).storage()?;
    if two_unit {
        tx.open_table(METADATA)
            .storage()?
            .insert(LAYOUT_KEY, TWO_UNIT_LAYOUT)
            .storage()?;
    } else {
        time::initialize(&tx, store_id)?;
    }
    write_info(
        &tx,
        StoreInfo {
            store_id,
            head: 0,
            events: 0,
            logical_payload_bytes: 0,
            stored_frame_bytes: 0,
            recovery_mode,
        },
    )?;
    tx.commit()
        .map_err(|error| Error::OutcomeUnknown(error.to_string()))
}

pub(crate) fn inspect(db: &impl ReadableDatabase) -> Result<StoreInfo> {
    inspect_bound(db, None)
}

pub(crate) fn inspect_bound(
    db: &impl ReadableDatabase,
    tier: Option<&crate::tier::Tier>,
) -> Result<StoreInfo> {
    inspect_inner(db, false, tier, true)
}

pub(crate) fn inspect_for_repair(
    db: &impl ReadableDatabase,
    tier: &crate::tier::Tier,
) -> Result<StoreInfo> {
    inspect_inner(db, false, Some(tier), false)
}

pub(crate) fn inspect_layout(db: &impl ReadableDatabase, two_unit: bool) -> Result<StoreInfo> {
    inspect_inner(db, two_unit, None, true)
}

fn inspect_inner(
    db: &impl ReadableDatabase,
    two_unit: bool,
    tier: Option<&crate::tier::Tier>,
    check_objects: bool,
) -> Result<StoreInfo> {
    let tx = db.begin_read().storage()?;
    let header = tx.open_table(METADATA).storage()?;
    let layout = header.get(LAYOUT_KEY).storage()?;
    if layout.is_some_and(|value| value.value() == TWO_UNIT_LAYOUT) != two_unit {
        return Err(Error::Unsupported("wrong store layout for this open path"));
    }
    let info = read_info(&tx)?;
    crate::commit::guarded::check_registry(&tx, info)?;
    crate::subscription::check_registry(&tx, info.store_id)?;
    crate::branch::check_registry(&tx, info)?;
    crate::partition::coverage(&tx, info, tier, check_objects)?;
    tx.open_table(REQUESTS).storage()?;
    tx.open_table(ENTITIES).storage()?;
    time::indexed(&tx, info)?;
    Ok(info)
}

pub(crate) fn read_info(tx: &ReadTransaction) -> Result<StoreInfo> {
    let table = tx.open_table(METADATA).storage()?;
    let bytes = table
        .get(KEY)
        .storage()?
        .ok_or(Error::Corrupt("no store header"))?;
    decode(bytes.value())
}

pub(crate) fn write_info(tx: &WriteTransaction, info: StoreInfo) -> Result<()> {
    let mode = match info.recovery_mode {
        RecoveryMode::Scan => 0,
        RecoveryMode::AllocatorSnapshot => 1,
    };
    let mut raw = [0; META_BYTES];
    raw[..8].copy_from_slice(HEADER);
    raw[8..24].copy_from_slice(&info.store_id.0);
    raw[24] = mode;
    for (chunk, value) in raw[25..].as_chunks_mut::<8>().0.iter_mut().zip([
        info.head,
        info.events,
        info.logical_payload_bytes,
        info.stored_frame_bytes,
    ]) {
        chunk.copy_from_slice(&value.to_be_bytes());
    }
    tx.open_table(METADATA)
        .storage()?
        .insert(KEY, raw.as_slice())
        .storage()?;
    Ok(())
}

fn decode(raw: &[u8]) -> Result<StoreInfo> {
    if raw.len() != META_BYTES || !raw.starts_with(HEADER) {
        return Err(Error::Unsupported("unknown QoreDB storage format"));
    }
    let recovery_mode = match raw[24] {
        0 => RecoveryMode::Scan,
        1 => RecoveryMode::AllocatorSnapshot,
        _ => return Err(Error::Unsupported("unknown recovery mode")),
    };
    let info = StoreInfo {
        store_id: StoreId(raw[8..24].try_into().expect("checked header length")),
        recovery_mode,
        head: number(&raw[25..33]),
        events: number(&raw[33..41]),
        logical_payload_bytes: number(&raw[41..49]),
        stored_frame_bytes: number(&raw[49..57]),
    };
    if info.events < info.head
        || (info.head == 0
            && (info.events != 0
                || info.logical_payload_bytes != 0
                || info.stored_frame_bytes != 0))
        || (info.head > 0 && info.stored_frame_bytes == 0)
    {
        return Err(Error::Corrupt("inconsistent store counters"));
    }
    Ok(info)
}

fn number(raw: &[u8]) -> u64 {
    u64::from_be_bytes(raw.try_into().expect("checked header length"))
}
