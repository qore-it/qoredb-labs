//! Postimages for this test's unpartitioned, unindexed, insert/update-only schema.
use super::super::{CONSUMERS, GUARDED};
use super::{BAD, LANE, Reply, Snapshot, ensure};
use crate::{Error, Result, Store, error::StorageResult, schema};
use redb::{ReadableTable, WriteTransaction};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Serialize, Deserialize, Debug, Eq, PartialEq)]
pub(super) enum Row {
    Meta(u8, Vec<u8>),
    Frame(u64, Vec<u8>),
    Request(String, (u64, [u8; 32], u16)),
    Guard(String, Vec<u8>),
    Consumer(String, Vec<u8>),
    Entity(String, schema::EntityRow),
    History(String, u64, u16),
    Time(String, i64, u64, u16),
}

impl Row {
    pub fn key(&self) -> String {
        match self {
            Self::Meta(k, _) => json!(["m", k]),
            Self::Frame(k, _) => json!(["f", k]),
            Self::Request(k, _) => json!(["r", k]),
            Self::Guard(k, _) => json!(["g", k]),
            Self::Consumer(k, _) => json!(["c", k]),
            Self::Entity(k, _) => json!(["e", k]),
            Self::History(k, n, _) => json!(["h", k, n]),
            Self::Time(k, t, n, _) => json!(["t", k, t, n]),
        }
        .to_string()
    }

    pub fn install(&self, tx: &WriteTransaction) -> Result<()> {
        macro_rules! insert {
            ($def:expr,$k:expr,$v:expr) => {{
                tx.open_table($def).storage()?.insert($k, $v).storage()?;
            }};
        }
        match self {
            Self::Meta(k, v) => insert!(schema::METADATA, *k, v.as_slice()),
            Self::Frame(k, v) => insert!(schema::FRAMES, *k, v.as_slice()),
            Self::Request(k, v) => insert!(schema::REQUESTS, k.as_str(), *v),
            Self::Guard(k, v) => insert!(GUARDED, k.as_str(), v.as_slice()),
            Self::Consumer(k, v) => insert!(CONSUMERS, k.as_str(), v.as_slice()),
            Self::Entity(k, v) => insert!(schema::ENTITIES, k.as_str(), *v),
            Self::History(k, n, v) => insert!(schema::HISTORY, (k.as_str(), *n), *v),
            Self::Time(k, t, n, v) => insert!(schema::TIME, (k.as_str(), *t, *n), *v),
        }
        Ok(())
    }
}

pub(super) fn capture(db: &Store, reply: &Reply) -> Result<Vec<Row>> {
    let snap = Snapshot::pin(db)?;
    capture_at(&snap, reply, snap.info.head)
}

pub(super) fn capture_at(snap: &Snapshot, reply: &Reply, position: u64) -> Result<Vec<Row>> {
    if snap.text || !snap.consumers {
        return Err(Error::Unsupported("Mooring schema"));
    }
    let read = &snap.read;
    let mut rows = Vec::new();
    for item in read
        .open_table(schema::METADATA)
        .storage()?
        .iter()
        .storage()?
    {
        let (k, v) = item.storage()?;
        rows.push(Row::Meta(k.value(), v.value().to_vec()));
    }
    macro_rules! value {
        ($table:expr,$key:expr) => {
            read.open_table($table)
                .storage()?
                .get($key)
                .storage()?
                .ok_or(BAD)?
                .value()
        };
    }
    match reply {
        Reply::Decision(_, req, out) => {
            let id = req.request_id.as_str();
            rows.push(Row::Request(id.into(), value!(schema::REQUESTS, id)));
            rows.push(Row::Guard(id.into(), value!(GUARDED, id).to_vec()));
            if let Some(n) = out.sequence {
                ensure(
                    n == position && n <= snap.info.head && req.mutations.len() == 2,
                    BAD,
                )?;
                rows.push(Row::Frame(n, value!(schema::FRAMES, n).to_vec()));
                for m in &req.mutations {
                    let entity = m.entity.as_str();
                    rows.push(Row::Entity(entity.into(), value!(schema::ENTITIES, entity)));
                    rows.push(Row::History(
                        entity.into(),
                        n,
                        value!(schema::HISTORY, (entity, n)),
                    ));
                    if let Some(t) = m.event_time {
                        rows.push(Row::Time(
                            entity.into(),
                            t,
                            n,
                            value!(schema::TIME, (entity, t, n)),
                        ));
                    }
                }
            }
        }
        Reply::Offered(_) | Reply::Acknowledged(_) => {
            rows.push(Row::Consumer(LANE.into(), value!(CONSUMERS, LANE).to_vec()));
        }
    }
    Ok(rows)
}
