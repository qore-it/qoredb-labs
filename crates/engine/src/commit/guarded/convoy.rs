//! Grouped guarded publication. Workers cannot choose or expose a prefix.
mod ranges;
mod tests;

use super::{TransactionOutcome, TransactionRequest, TransactionStatus, registry};
use crate::commit::{MAX_SERIES, add, publish_default_position, request_digest};
use crate::error::StorageResult;
use crate::schema::{self, REQUESTS};
use crate::{CommitRequest, Cut, Error, Result, Store, StoreInfo, observe_health, require_health};
use ranges::Workers;
use redb::{ReadTransaction, ReadableDatabase};
use std::cell::Cell;
use std::sync::Arc;
use std::time::Instant;

type Hash = [u8; 32];

enum Kind {
    Fresh,
    Replay(TransactionOutcome),
    Duplicate(usize),
}

struct Member {
    base: Cut,
    request: TransactionRequest,
    body: CommitRequest,
    payload: usize,
    body_hash: Hash,
    intent: Hash,
    kind: Kind,
}

struct Parent {
    read: ReadTransaction,
    info: StoreInfo,
    members: Vec<Member>,
}

impl Parent {
    fn pin(db: &Store, requests: Vec<(Cut, TransactionRequest)>) -> Result<Self> {
        db.require_ordinary()?;
        if db.tier.is_some() {
            return Err(Error::Unsupported("Convoy requires local main"));
        }
        if !(1..=MAX_SERIES).contains(&requests.len()) {
            return Err(Error::Limit("Convoy requires 1..=8 requests"));
        }
        let read = db.db.begin_read().storage()?;
        let info = schema::read_info(&read)?;
        registry::check_registry(&read, info)?;
        let mut members: Vec<Member> = Vec::with_capacity(requests.len());
        for (base, request) in requests {
            if base.store_id != info.store_id || base.sequence > info.head {
                return Err(Error::Invalid("foreign or future cohort base"));
            }
            let (body, payload) = request.validate()?;
            let body_hash = request_digest(&body)?;
            let intent = registry::digest(base, &request.conditions, body_hash)?;
            let kind = if let Some(index) = members
                .iter()
                .position(|m| m.request.request_id == request.request_id)
            {
                if members[index].base != base || members[index].request != request {
                    return Err(Error::RequestConflict);
                }
                Kind::Duplicate(index)
            } else if let Some((prior, out)) =
                registry::get(&read, info, &request.request_id, None)?
            {
                if out.base.is_none()
                    || prior != registry::binding(intent, &out, body.mutations.len())?
                {
                    return Err(Error::RequestConflict);
                }
                Kind::Replay(out)
            } else {
                Kind::Fresh
            };
            members.push(Member {
                base,
                request,
                body,
                payload,
                body_hash,
                intent,
                kind,
            });
        }
        Ok(Self {
            read,
            info,
            members,
        })
    }

    fn decide(&self, evidence: &[ranges::Part]) -> Result<(Vec<TransactionOutcome>, u8)> {
        let mut head = self.info.head;
        let mut accepted = 0;
        let mut outcomes: Vec<TransactionOutcome> = Vec::with_capacity(self.members.len());
        for (i, member) in self.members.iter().enumerate() {
            let outcome = match &member.kind {
                Kind::Replay(prior) => prior.clone(),
                Kind::Duplicate(index) => outcomes[*index].clone(),
                Kind::Fresh => {
                    let conflict = ranges::first(evidence, i, accepted, &member.request)?;
                    let checked_through = head;
                    let (status, sequence, events) = if conflict.is_some() {
                        (TransactionStatus::Conflict, None, 0)
                    } else if member.body.mutations.is_empty() {
                        (TransactionStatus::ReadOnly, None, 0)
                    } else {
                        head = add(head, 1)?;
                        accepted |= 1 << i;
                        (
                            TransactionStatus::Committed,
                            Some(head),
                            member.body.mutations.len() as u16,
                        )
                    };
                    TransactionOutcome {
                        store_id: self.info.store_id,
                        request_id: member.request.request_id.clone(),
                        base: Some(member.base.sequence),
                        checked_through,
                        status,
                        sequence,
                        events,
                        conflict,
                    }
                }
            };
            outcomes.push(outcome);
        }
        Ok((outcomes, accepted))
    }

    fn publish(&self, db: &Store, outcomes: &[TransactionOutcome]) -> Result<()> {
        require_health(&db.poisoned)?;
        if !self.members.iter().any(|m| matches!(m.kind, Kind::Fresh)) {
            return Ok(());
        }
        let mut info = self.info;
        let tx = db.begin_write()?;
        let mut stage = || -> Result<()> {
            for (member, result) in self.members.iter().zip(outcomes) {
                if !matches!(member.kind, Kind::Fresh) {
                    continue;
                }
                if result.checked_through != info.head {
                    return Err(Error::Corrupt("cohort applied out of order"));
                }
                let body = &member.body;
                let binding = registry::binding(member.intent, result, body.mutations.len())?;
                if let Some(sequence) = result.sequence {
                    publish_default_position(
                        &tx,
                        body,
                        &mut info,
                        sequence,
                        binding,
                        member.payload,
                    )?;
                } else if tx
                    .open_table(REQUESTS)
                    .storage()?
                    .insert(body.request_id.as_str(), (info.head, binding, 0))
                    .storage()?
                    .is_some()
                {
                    return Err(Error::Corrupt("duplicate decision in cohort"));
                }
                registry::record(&tx, result, &member.request, member.body_hash)?;
            }
            if info.head != self.info.head {
                schema::write_info(&tx, info)?;
            }
            require_health(&db.poisoned)
        };
        if let Err(error) = stage() {
            tx.abort().storage()?;
            return Err(error);
        }
        crash(false);
        tx.commit()
            .map_err(|e| Error::OutcomeUnknown(e.to_string()))?;
        crash(true);
        if require_health(&db.poisoned).is_err() {
            return Err(Error::OutcomeUnknown("audit failure during cohort".into()));
        }
        if info.head != self.info.head {
            db.notify_subscribers(info.head);
        }
        Ok(())
    }
}

pub(crate) struct Resolvers(Workers);

pub(crate) struct Resolved {
    pub outcomes: Vec<TransactionOutcome>,
    pub accepted: u8,
    pub start: Instant,
    pub end: Instant,
    pub lanes: [[Instant; 2]; 4],
}

impl Resolvers {
    pub(crate) fn new(parallel: bool) -> Result<Self> {
        Ok(Self(Workers::new(parallel)?))
    }

    pub(crate) fn transact(
        &self,
        db: &mut Store,
        requests: Vec<(Cut, TransactionRequest)>,
    ) -> Result<Resolved> {
        observe_health(&db.poisoned, || {
            let parent = Arc::new(Parent::pin(db, requests)?);
            let start = Instant::now();
            let evidence = self.0.collect(&parent)?;
            let (outcomes, accepted) = parent.decide(&evidence)?;
            let end = Instant::now();
            let lanes = evidence.map(|part| part.interval);
            parent.publish(db, &outcomes)?;
            Ok(Resolved {
                outcomes,
                accepted,
                start,
                end,
                lanes,
            })
        })
    }
}

thread_local! {
    static EXIT: Cell<Option<bool>> = const { Cell::new(None) };
}

fn set_crash(after: bool) {
    EXIT.set(Some(after));
}

fn crash(after: bool) {
    if EXIT.get() == Some(after) {
        std::process::exit(if after { 90 } else { 89 });
    }
}
