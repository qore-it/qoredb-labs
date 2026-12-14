use super::SubscriptionStatus;
use crate::error::StorageResult;
use crate::frame::{self, RuleCompression};
use crate::schema::{METADATA, SUBSCRIPTIONS_KEY};
use crate::{
    Error, MAX_MUTATIONS, RecoveryMode, Result, StoreId, StoreInfo, begin_write, require_health,
};
use redb::{Database, ReadTransaction, ReadableTable, ReadableTableMetadata, TableDefinition};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::sync::atomic::AtomicBool;

const CONSUMERS: TableDefinition<&str, &[u8]> = TableDefinition::new("qoredb.subscriptions.v1");
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct State {
    pub store_id: StoreId,
    pub name: String,
    pub started_after: u64,
    pub acknowledged: u64,
    pub last_ack: Option<String>,
    pub pending: Option<Offer>,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Offer {
    pub head: u64,
    pub through: u64,
    pub nonce: [u8; 16],
    pub token: String,
}

pub(super) fn valid_token(token: &str) -> bool {
    token.len() == 64
        && token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl State {
    pub fn new(store_id: StoreId, name: &str, after: u64) -> Self {
        Self {
            store_id,
            name: name.into(),
            started_after: after,
            acknowledged: after,
            last_ack: None,
            pending: None,
        }
    }

    fn validate(&self, info: &StoreInfo, name: &str) -> Result<()> {
        if self.store_id != info.store_id
            || self.name != name
            || !(self.started_after..=info.head).contains(&self.acknowledged)
            || self.last_ack.is_some() != (self.acknowledged > self.started_after)
            || self.last_ack.as_deref().is_some_and(|s| !valid_token(s))
            || self.pending.as_ref().is_some_and(|p| {
                p.through <= self.acknowledged
                    || p.through - self.acknowledged > MAX_MUTATIONS as u64
                    || p.through > p.head
                    || p.head > info.head
                    || !valid_token(&p.token)
                    || self.last_ack.as_ref() == Some(&p.token)
            })
        {
            return Err(Error::Corrupt("invalid consumer checkpoint"));
        }
        Ok(())
    }

    pub fn status(&self, head: u64) -> SubscriptionStatus {
        SubscriptionStatus {
            store_id: self.store_id,
            name: self.name.clone(),
            started_after: self.started_after,
            acknowledged: self.acknowledged,
            pending_through: self.pending.as_ref().map(|p| p.through),
            head,
            lag: head - self.acknowledged,
        }
    }
}

fn encode(value: &impl Serialize) -> Result<Vec<u8>> {
    frame::pack(&frame::canonical(value)?, &RuleCompression)
}

fn decode<T: DeserializeOwned>(raw: &[u8]) -> Result<T> {
    if frame::declared_size(raw)? > 4096 {
        return Err(Error::Corrupt("oversized subscription record"));
    }
    serde_json::from_slice(&frame::unpack(raw)?)
        .map_err(|_| Error::Corrupt("invalid subscription record"))
}

fn count(meta: &impl ReadableTable<u8, &'static [u8]>, store: StoreId) -> Result<u64> {
    let Some(row) = meta.get(SUBSCRIPTIONS_KEY).storage()? else {
        return Ok(0);
    };
    let (id, n): (StoreId, u64) = decode(row.value())?;
    if store != id || n == 0 {
        return Err(Error::Corrupt("invalid subscription registry header"));
    }
    Ok(n)
}

pub(crate) fn check_registry(read: &ReadTransaction, store: StoreId) -> Result<()> {
    let n = count(&read.open_table(METADATA).storage()?, store)?;
    if n != 0 && read.open_table(CONSUMERS).storage()?.len().storage()? != n {
        return Err(Error::Corrupt("missing consumer checkpoint"));
    }
    Ok(())
}

pub(super) fn find(read: &ReadTransaction, info: &StoreInfo, name: &str) -> Result<Option<State>> {
    let n = count(&read.open_table(METADATA).storage()?, info.store_id)?;
    if n == 0 {
        return Ok(None);
    }
    let records = read.open_table(CONSUMERS).storage()?;
    if records.len().storage()? != n {
        return Err(Error::Corrupt("missing consumer checkpoint"));
    }
    let Some(row) = records.get(name).storage()? else {
        return Ok(None);
    };
    let state: State = decode(row.value())?;
    state.validate(info, name)?;
    Ok(Some(state))
}

// Recheck the exact prior checkpoint under the writer, after reading bodies.
pub(super) fn persist(
    db: &Database,
    mode: RecoveryMode,
    poisoned: &AtomicBool,
    prior: Option<&State>,
    next: &State,
) -> Result<()> {
    let tx = begin_write(db, mode)?;
    {
        let mut meta = tx.open_table(METADATA).storage()?;
        let mut records = tx.open_table(CONSUMERS).storage()?;
        let n = count(&meta, next.store_id)?;
        if n != records.len().storage()? {
            return Err(Error::Corrupt("incomplete consumer registry"));
        }
        let current: Option<State> = records
            .get(next.name.as_str())
            .storage()?
            .map(|entry| decode(entry.value()))
            .transpose()?;
        if current.as_ref() != prior {
            if current.as_ref() == Some(next) {
                return Ok(());
            }
            return Err(Error::Invalid(
                "subscription changed concurrently; poll again",
            ));
        }
        if prior.is_none() {
            let total = n
                .checked_add(1)
                .ok_or(Error::Limit("subscription count exhausted"))?;
            meta.insert(
                SUBSCRIPTIONS_KEY,
                encode(&(next.store_id, total))?.as_slice(),
            )
            .storage()?;
        }
        records
            .insert(next.name.as_str(), encode(next)?.as_slice())
            .storage()?;
    }
    require_health(poisoned)?;
    #[cfg(test)]
    super::crash::reach(false);
    tx.commit()
        .map_err(|e| Error::OutcomeUnknown(e.to_string()))?;
    #[cfg(test)]
    super::crash::reach(true);
    if require_health(poisoned).is_err() {
        return Err(Error::OutcomeUnknown(
            "concurrent audit failure during checkpoint".into(),
        ));
    }
    Ok(())
}
