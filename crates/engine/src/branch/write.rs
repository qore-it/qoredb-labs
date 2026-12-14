use super::catalog::{
    DECISIONS, FRAMES, Header, Layer, Snapshot, TIMES, VERSIONS, add, decode, encode,
};
use super::read::LocalFrame;
use super::{BranchCut, BranchInfo, BranchOrder, BranchOutcome, BranchTransaction, MAIN};
use crate::commit::{make_version, request_digest};
use crate::error::StorageResult;
use crate::types::{MAX_EXAMINED, validate_id};
use crate::{
    CommitRequest, Condition, Conflict, Error, Mutation, Result, Selector, Store, StoreId,
    Transaction, TransactionOutcome, TransactionRequest, TransactionStatus, VersionId, frame,
};
use redb::WriteTransaction;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

type Hash = [u8; 32];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    branch_id: StoreId,
    order: BranchOrder,
    outcome: TransactionOutcome,
    conditions: Vec<Condition>,
    writes: usize,
    body: Hash,
    versions: Option<Hash>,
    binding: Hash,
}

impl Decision {
    fn verify(&self, view: &Snapshot, owner: &Layer, id: &str) -> Result<()> {
        let r = &self.outcome;
        let base = r
            .base
            .ok_or(Error::Corrupt("branch decision lacks a base"))?;
        let valid = match (r.status, r.conflict) {
            (TransactionStatus::Committed, None) => {
                r.events != 0
                    && r.events as usize == self.writes
                    && r.sequence == Some(add(r.checked_through, 1)?)
                    && r.sequence.is_some_and(|s| s <= owner.through)
            }
            (TransactionStatus::ReadOnly, None) => self.writes == 0 && !self.conditions.is_empty(),
            (TransactionStatus::Conflict, Some(Conflict::Condition { index })) => {
                index < self.conditions.len()
            }
            (TransactionStatus::Conflict, Some(Conflict::Write { index })) => index < self.writes,
            _ => false,
        };
        if !valid
            || self.branch_id != owner.id
            || r.store_id != view.main.store_id
            || r.request_id != id
            || base > r.checked_through
            || self.versions.is_some() != r.sequence.is_some()
            || !(owner.start..=owner.through).contains(&r.checked_through)
            || self.order.main > view.main.head
            || self.order.serial <= owner.serial
            || self.order.serial > view.header.serial()?
            || (r.status != TransactionStatus::Committed && (r.events != 0 || r.sequence.is_some()))
            || self.binding != self.digest()?
        {
            return Err(Error::Corrupt("inconsistent branch decision"));
        }
        Ok(())
    }

    fn digest(&self) -> Result<Hash> {
        let mut h = Sha256::new();
        h.update(b"qoredb/branch/decision/v1\0");
        h.update(frame::canonical(&(
            self.branch_id,
            self.order,
            &self.outcome,
            &self.conditions,
            self.writes,
            self.body,
            self.versions,
        ))?);
        Ok(h.finalize().into())
    }

    fn public(self, name: &str) -> BranchOutcome {
        BranchOutcome {
            branch: name.to_owned(),
            branch_id: self.branch_id,
            order: self.order,
            outcome: self.outcome,
        }
    }
}

fn decision(view: &Snapshot, owner: &Layer, id: &str) -> Result<Option<Decision>> {
    let table = view.read.open_table(DECISIONS).storage()?;
    let Some(raw) = table.get((owner.serial, id)).storage()? else {
        return Ok(None);
    };
    let result: Decision = decode(raw.value())?;
    result.verify(view, owner, id)?;
    Ok(Some(result))
}

pub(super) fn check_group(view: &Snapshot, owner: &Layer, group: &BranchTransaction) -> Result<()> {
    let proof = decision(view, owner, &group.request_id)?
        .ok_or(Error::Corrupt("branch receipt missing"))?;
    verify_group(&proof, group)
}

fn verify_group(proof: &Decision, group: &BranchTransaction) -> Result<()> {
    let versions: Vec<_> = group.events.iter().map(|v| &v.version).collect();
    let request = CommitRequest {
        request_id: group.request_id.clone(),
        mutations: group
            .events
            .iter()
            .map(|item| {
                let v = &item.version;
                Mutation {
                    entity: v.entity.clone(),
                    operation: v.operation.clone(),
                    event_time: v.event_time,
                }
            })
            .collect(),
    };
    if proof.outcome.sequence != Some(group.sequence)
        || proof.order != group.order
        || usize::from(proof.outcome.events) != request.mutations.len()
        || proof.body != request_digest(&request)?
        || proof.versions != Some(Sha256::digest(frame::canonical(&versions)?).into())
    {
        return Err(Error::Corrupt("branch decision disagrees with authority"));
    }
    Ok(())
}

fn lookup(view: &Snapshot, id: &str) -> Result<Option<Decision>> {
    let owner = view
        .layers
        .first()
        .ok_or(Error::Corrupt("missing branch owner"))?;
    if owner.serial == 0 {
        return Err(Error::Invalid("use the main outcome API"));
    }
    let Some(stored) = decision(view, owner, id)? else {
        return Ok(None);
    };
    if let Some(seq) = stored.outcome.sequence {
        let group = view.transaction(seq, &mut 0)?;
        if group.request_id != id {
            return Err(Error::Corrupt("wrong branch request ID"));
        }
        verify_group(&stored, &group)?;
    }
    Ok(Some(stored))
}

impl Store {
    pub fn branch_outcome(&self, name: &str, id: &str) -> Result<Option<BranchOutcome>> {
        validate_id(id)?;
        self.observe(|| {
            let view = Snapshot::open(self, name, None)?;
            Ok(lookup(&view, id)?.map(|d| d.public(name)))
        })
    }

    pub fn branch_transact(
        &mut self,
        base: &BranchCut,
        request: &TransactionRequest,
    ) -> Result<BranchOutcome> {
        if base.branch == MAIN {
            return Err(Error::Invalid("use transact for main"));
        }
        crate::observe_health(&self.poisoned, || {
            let (body, payload) = request.validate()?;
            let view = Snapshot::open(self, &base.branch, None)?;
            view.check(base)?;
            let hash = request_digest(&body)?;
            if let Some(prior) = lookup(&view, &request.request_id)? {
                if prior.outcome.base != Some(base.sequence)
                    || prior.conditions != request.conditions
                    || prior.body != hash
                {
                    return Err(Error::RequestConflict);
                }
                crate::require_health(&self.poisoned)?;
                return Ok(prior.public(&base.branch));
            }
            let mut info = view
                .target
                .clone()
                .ok_or(Error::Invalid("missing branch"))?;
            let mut header = view.header;
            let order = header.next(view.main.head)?;
            let mut decoded = 0;
            let conflict = validate(&view, base.sequence, request, &mut decoded)?;
            let (status, sequence, events) = if conflict.is_some() {
                (TransactionStatus::Conflict, None, 0)
            } else if body.mutations.is_empty() {
                (TransactionStatus::ReadOnly, None, 0)
            } else {
                (
                    TransactionStatus::Committed,
                    Some(add(info.head, 1)?),
                    body.mutations.len() as u16,
                )
            };
            let group = sequence
                .map(|seq| stage(&view, &body, seq, order, &mut decoded))
                .transpose()?;
            let versions = group
                .as_ref()
                .map(|g| {
                    frame::canonical(&g.transaction.events)
                        .map(|bytes| Sha256::digest(bytes).into())
                })
                .transpose()?;
            let mut proof = Decision {
                branch_id: info.branch_id,
                order,
                outcome: TransactionOutcome {
                    store_id: info.store_id,
                    request_id: body.request_id.clone(),
                    base: Some(base.sequence),
                    checked_through: info.head,
                    status,
                    sequence,
                    events,
                    conflict,
                },
                conditions: request.conditions.clone(),
                body: hash,
                writes: body.mutations.len(),
                versions,
                binding: [0; 32],
            };
            proof.binding = proof.digest()?;
            drop(view);
            let tx = self.begin_write()?;
            if let Some(group) = group {
                append(&tx, &mut info, &mut header, group, payload)?;
            }
            if tx
                .open_table(DECISIONS)
                .storage()?
                .insert(
                    (info.created.serial, body.request_id.as_str()),
                    encode(&proof)?.as_slice(),
                )
                .storage()?
                .is_some()
            {
                return Err(Error::Corrupt("branch request identity already in use"));
            }
            header.decisions = add(header.decisions, 1)?;
            header.save(&tx, &info)?;
            self.publish_branch(tx)?;
            Ok(proof.public(&base.branch))
        })
    }
}

fn validate(
    view: &Snapshot,
    base: u64,
    request: &TransactionRequest,
    decoded: &mut usize,
) -> Result<Option<Conflict>> {
    let mut scanned = 0;
    let unchanged = |key: &str| {
        view.latest(key)
            .map(|id| id.is_none_or(|v| v.transaction <= base))
    };
    for (index, c) in request.conditions.iter().enumerate() {
        let passes = match c {
            Condition::Unchanged { entity } => unchanged(entity)?,
            Condition::Absent { entity } => view.latest(entity)?.is_none(),
            Condition::Version { entity, version } => {
                version.transaction <= base && view.latest(entity)? == Some(*version)
            }
            Condition::Head {} => view.cut.sequence == base,
            Condition::Empty { start, end } | Condition::Range { start, end } => {
                let mut cursor = None;
                let mut valid = true;
                while let Some(key) = view.next_key(start, cursor.as_deref())? {
                    if key >= *end {
                        break;
                    }
                    scanned += 1;
                    if scanned > MAX_EXAMINED {
                        return Err(Error::Limit("branch range validation budget"));
                    }
                    if !unchanged(&key)?
                        || (matches!(c, Condition::Empty { .. })
                            && view
                                .point(&key, Selector::Latest, decoded)?
                                .is_some_and(|v| !v.operation.is_deleted()))
                    {
                        valid = false;
                        break;
                    }
                    cursor = Some(key);
                }
                valid
            }
        };
        if !passes {
            return Ok(Some(Conflict::Condition { index }));
        }
    }
    for (index, m) in request.mutations.iter().enumerate() {
        if !unchanged(&m.entity)? {
            return Ok(Some(Conflict::Write { index }));
        }
    }
    Ok(None)
}

fn stage(
    view: &Snapshot,
    request: &CommitRequest,
    sequence: u64,
    order: BranchOrder,
    decoded: &mut usize,
) -> Result<LocalFrame> {
    let mut events = Vec::with_capacity(request.mutations.len());
    for (ordinal, m) in request.mutations.iter().enumerate() {
        let prior = view.point(&m.entity, Selector::Latest, decoded)?;
        let latest = prior.as_ref().map(|v| v.id);
        let live = prior.as_ref().and_then(|v| {
            if v.operation.is_deleted() {
                v.prior_live
            } else {
                Some(v.id)
            }
        });
        let id = VersionId {
            transaction: sequence,
            ordinal: ordinal as u16,
        };
        events.push(make_version(m, id, latest, live)?);
    }
    Ok(LocalFrame {
        branch_id: view.cut.branch_id,
        order,
        transaction: Transaction {
            store_id: view.main.store_id,
            sequence,
            request_id: request.request_id.clone(),
            events,
        },
    })
}

fn append(
    tx: &WriteTransaction,
    info: &mut BranchInfo,
    header: &mut Header,
    group: LocalFrame,
    payload: usize,
) -> Result<()> {
    let serial = info.created.serial;
    let seq = group.transaction.sequence;
    let raw = encode(&group)?;
    if tx
        .open_table(FRAMES)
        .storage()?
        .insert((serial, seq), raw.as_slice())
        .storage()?
        .is_some()
    {
        return Err(Error::Corrupt("duplicate branch position"));
    }
    let mut versions = tx.open_table(VERSIONS).storage()?;
    let mut times = tx.open_table(TIMES).storage()?;
    for event in &group.transaction.events {
        let key = event.entity.as_str();
        if versions
            .insert((serial, key, seq), event.id.ordinal)
            .storage()?
            .is_some()
        {
            return Err(Error::Corrupt("duplicate branch history entry"));
        }
        if let Some(t) = event.event_time {
            if times
                .insert((serial, key, t, seq), event.id.ordinal)
                .storage()?
                .is_some()
            {
                return Err(Error::Corrupt("duplicate branch effective time"));
            }
            header.timed = add(header.timed, 1)?;
        }
    }
    let n = group.transaction.events.len() as u64;
    header.frames = add(header.frames, 1)?;
    header.payload_bytes = add(header.payload_bytes, payload as u64)?;
    header.frame_bytes = add(header.frame_bytes, raw.len() as u64)?;
    header.versions = add(header.versions, n)?;
    info.head = seq;
    info.own_events = add(info.own_events, n)?;
    info.own_payload_bytes = add(info.own_payload_bytes, payload as u64)?;
    info.own_frame_bytes = add(info.own_frame_bytes, raw.len() as u64)?;
    Ok(())
}
