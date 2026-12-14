use super::{Condition, Conflict, TransactionOutcome, TransactionRequest, TransactionStatus};
use crate::commit::{add, request_digest};
use crate::error::StorageResult;
use crate::frame::{self, RuleCompression};
use crate::schema::{FRAMES, GUARDED_KEY, METADATA, REQUESTS};
use crate::{CommitRequest, Cut, Error, Mutation, Result, StoreId, StoreInfo};
use redb::{
    ReadTransaction, ReadableTable, ReadableTableMetadata, TableDefinition, WriteTransaction,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

const DECISIONS: TableDefinition<&str, &[u8]> = TableDefinition::new("qoredb.guarded.v1");
type Hash = [u8; 32];
type RequestRow = (u64, Hash, u16);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Counts {
    store: StoreId,
    decisions: u64,
    without_events: u64,
}

// Keep one body, in the committed frame. Failed submissions retain no payload.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    result: TransactionOutcome,
    conditions: Vec<Condition>,
    writes: usize,
    body_hash: Hash,
}

fn encode(record: &impl Serialize) -> Result<Vec<u8>> {
    frame::pack(&frame::canonical(record)?, &RuleCompression)
}

fn decode<T: DeserializeOwned>(raw: &[u8]) -> Result<T> {
    serde_json::from_slice(&frame::unpack(raw)?)
        .map_err(|_| Error::Corrupt("invalid transaction decision record"))
}

pub(super) fn digest(base: Cut, conditions: &[Condition], body_hash: Hash) -> Result<Hash> {
    let mut hash = Sha256::new();
    hash.update(b"qoredb/transaction/v1\0");
    hash.update(frame::canonical(&(base, conditions, body_hash))?);
    Ok(hash.finalize().into())
}

pub(super) fn binding(intent: Hash, result: &TransactionOutcome, writes: usize) -> Result<Hash> {
    let mut hash = Sha256::new();
    hash.update(b"qoredb/transaction-decision/v1\0");
    hash.update(intent);
    hash.update(frame::canonical(&(result, writes))?);
    Ok(hash.finalize().into())
}

fn counts(table: &impl ReadableTable<u8, &'static [u8]>, id: StoreId) -> Result<Counts> {
    let Some(row) = table.get(GUARDED_KEY).storage()? else {
        return Ok(Counts {
            store: id,
            decisions: 0,
            without_events: 0,
        });
    };
    let header: Counts = decode(row.value())?;
    if header.store != id || header.decisions == 0 || header.without_events > header.decisions {
        return Err(Error::Corrupt("invalid transaction decision counters"));
    }
    Ok(header)
}

pub(crate) fn check_registry(read: &ReadTransaction, info: StoreInfo) -> Result<()> {
    let header = counts(&read.open_table(METADATA).storage()?, info.store_id)?;
    let requests = read.open_table(REQUESTS).storage()?.len().storage()?;
    if requests.checked_sub(header.without_events) != Some(info.head)
        || header.decisions > requests
        || (header.decisions > 0
            && read.open_table(DECISIONS).storage()?.len().storage()? != header.decisions)
    {
        return Err(Error::Corrupt("incomplete request or decision registry"));
    }
    Ok(())
}

pub(super) fn record(
    tx: &WriteTransaction,
    result: &TransactionOutcome,
    request: &TransactionRequest,
    body_hash: Hash,
) -> Result<()> {
    let mut meta = tx.open_table(METADATA).storage()?;
    let mut header = counts(&meta, result.store_id)?;
    let mut decisions = tx.open_table(DECISIONS).storage()?;
    let raw = encode(&Decision {
        result: result.clone(),
        conditions: request.conditions.clone(),
        writes: request.mutations.len(),
        body_hash,
    })?;
    if decisions.len().storage()? != header.decisions
        || decisions
            .insert(request.request_id.as_str(), raw.as_slice())
            .storage()?
            .is_some()
    {
        return Err(Error::Corrupt("missing or duplicate guarded decision"));
    }
    header.decisions = add(header.decisions, 1)?;
    if result.sequence.is_none() {
        header.without_events = add(header.without_events, 1)?;
    }
    meta.insert(GUARDED_KEY, encode(&header)?.as_slice())
        .storage()?;
    Ok(())
}

fn decision(read: &ReadTransaction, request_id: &str) -> Result<Option<Decision>> {
    if read
        .open_table(METADATA)
        .storage()?
        .get(GUARDED_KEY)
        .storage()?
        .is_none()
    {
        return Ok(None);
    }
    read.open_table(DECISIONS)
        .storage()?
        .get(request_id)
        .storage()?
        .map(|r| decode(r.value()))
        .transpose()
}

fn verify(
    proof: &Decision,
    store_id: StoreId,
    request_id: &str,
    (position, expected, events): RequestRow,
) -> Result<()> {
    let r = &proof.result;
    let base = r.base.ok_or(Error::Corrupt("missing transaction base"))?;
    let intent = digest(
        Cut {
            store_id,
            sequence: base,
        },
        &proof.conditions,
        proof.body_hash,
    )?;
    let consistent = match (r.status, r.conflict) {
        (TransactionStatus::Committed, None) => {
            events != 0
                && proof.writes == usize::from(events)
                && r.sequence == Some(position)
                && r.checked_through.checked_add(1) == r.sequence
        }
        (TransactionStatus::ReadOnly, None) => proof.writes == 0 && !proof.conditions.is_empty(),
        (TransactionStatus::Conflict, Some(Conflict::Condition { index })) => {
            index < proof.conditions.len()
        }
        (TransactionStatus::Conflict, Some(Conflict::Write { index })) => index < proof.writes,
        _ => false,
    };
    if !consistent
        || r.store_id != store_id
        || r.request_id != request_id
        || base > r.checked_through
        || r.events != events
        || (r.status != TransactionStatus::Committed
            && (r.sequence.is_some() || r.checked_through != position || events != 0))
        || binding(intent, r, proof.writes)? != expected
    {
        return Err(Error::Corrupt("request and guarded decision disagree"));
    }
    Ok(())
}

pub(crate) fn check_commit(
    read: &ReadTransaction,
    store_id: StoreId,
    seq: u64,
    body: &CommitRequest,
    row: RequestRow,
) -> Result<TransactionOutcome> {
    let body_hash = request_digest(body)?;
    if row.0 != seq || seq == 0 || row.2 as usize != body.mutations.len() {
        return Err(Error::Corrupt("request position or event count mismatch"));
    }
    if let Some(proof) = decision(read, &body.request_id)? {
        verify(&proof, store_id, &body.request_id, row)?;
        if proof.body_hash != body_hash {
            return Err(Error::Corrupt(
                "guarded intent disagrees with committed frame",
            ));
        }
        return Ok(proof.result);
    }
    if row.1 != body_hash {
        return Err(Error::Corrupt(
            "request intent disagrees with committed frame",
        ));
    }
    Ok(TransactionOutcome {
        store_id,
        request_id: body.request_id.clone(),
        base: None,
        checked_through: seq - 1,
        status: TransactionStatus::Committed,
        sequence: Some(seq),
        events: row.2,
        conflict: None,
    })
}

pub(super) fn get(
    read: &ReadTransaction,
    info: StoreInfo,
    request_id: &str,
) -> Result<Option<(Hash, TransactionOutcome)>> {
    let requests = read.open_table(REQUESTS).storage()?;
    let Some(entry) = requests.get(request_id).storage()? else {
        if decision(read, request_id)?.is_some() {
            return Err(Error::Corrupt("decision has no request identity"));
        }
        return Ok(None);
    };
    let row @ (position, expected, events) = entry.value();
    if position > info.head {
        return Err(Error::Corrupt("request points past head"));
    }
    let outcome = if events == 0 {
        let proof =
            decision(read, request_id)?.ok_or(Error::Corrupt("missing transaction decision"))?;
        verify(&proof, info.store_id, request_id, row)?;
        proof.result
    } else {
        let frames = read.open_table(FRAMES).storage()?;
        let stored = crate::read::get_frame(&frames, position)?;
        let tx = frame::decode(stored.value(), info.store_id, position)?;
        if tx.request_id != request_id {
            return Err(Error::Corrupt("frame has wrong request identity"));
        }
        let body = CommitRequest {
            request_id: tx.request_id,
            mutations: tx
                .events
                .into_iter()
                .map(|v| Mutation {
                    entity: v.entity,
                    event_time: v.event_time,
                    operation: v.operation,
                })
                .collect(),
        };
        check_commit(read, info.store_id, position, &body, row)?
    };
    Ok(Some((expected, outcome)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Condition, PageLimits, Store, StoreOptions};
    use redb::ReadableDatabase;

    #[test]
    fn rehashed_conflict_cannot_replace_a_read_only_outcome() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Store::create(dir.path().join("db"), StoreOptions::default()).unwrap();
        let mut request = db.begin_transaction("read").unwrap();
        request.require(Condition::Head {}).unwrap();
        request.commit(&mut db).unwrap();
        let mut changed = decision(&db.db.begin_read().unwrap(), "read")
            .unwrap()
            .unwrap();
        changed.result.status = TransactionStatus::Conflict;
        changed.result.conflict = Some(Conflict::Condition { index: 0 });
        let tx = db.begin_write().unwrap();
        tx.open_table(DECISIONS)
            .unwrap()
            .insert("read", encode(&changed).unwrap().as_slice())
            .unwrap();
        tx.commit().unwrap();
        assert!(matches!(db.outcome("read"), Err(Error::Corrupt(_))));
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    }

    #[test]
    fn missing_decisions_do_not_mean_never_submitted() {
        for remove_request in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("db");
            let mut db = Store::create(&root, StoreOptions::default()).unwrap();
            let mut request = db.begin_transaction("once").unwrap();
            request.require(Condition::Head {}).unwrap();
            request.commit(&mut db).unwrap();
            let tx = db.begin_write().unwrap();
            if remove_request {
                tx.open_table(REQUESTS).unwrap().remove("once").unwrap();
            } else {
                tx.open_table(DECISIONS).unwrap().remove("once").unwrap();
            }
            tx.commit().unwrap();
            assert!(matches!(db.outcome("once"), Err(Error::Corrupt(_))));
            drop(db);
            assert!(matches!(
                Store::open(&root, StoreOptions::default()),
                Err(Error::Corrupt(_))
            ));
        }
    }

    #[test]
    fn changed_condition_is_caught_by_the_business_feed_audit() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Store::create(dir.path().join("db"), StoreOptions::default()).unwrap();
        let mut request = db.begin_transaction("write").unwrap();
        request.require(Condition::Head {}).unwrap();
        request
            .write(Mutation {
                entity: "a".into(),
                event_time: None,
                operation: crate::Operation::Put {
                    payload: "hello".into(),
                },
            })
            .unwrap();
        request.commit(&mut db).unwrap();
        let mut changed = decision(&db.db.begin_read().unwrap(), "write")
            .unwrap()
            .unwrap();
        changed.conditions.clear();
        let tx = db.begin_write().unwrap();
        tx.open_table(DECISIONS)
            .unwrap()
            .insert("write", encode(&changed).unwrap().as_slice())
            .unwrap();
        tx.commit().unwrap();
        let cut = db.pin(None).unwrap();
        assert!(matches!(
            db.audit_page(cut, 0, PageLimits::default()),
            Err(Error::Corrupt(_))
        ));
    }
}
