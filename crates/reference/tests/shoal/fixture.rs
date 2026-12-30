//! Exact ordinary outcomes for the shoal fixture, plus hot-shard arrivals.
use super::codec::{Capsule, HOT, intent_bytes, map_name, shard};
use super::{fixture, history};
use qoredb::{
    BranchOrder, Conflict, Cut, Error, Mutation, Operation, TransactionRequest, TransactionStatus,
};
use std::collections::BTreeSet;

pub struct Fixture {
    pub rows: Vec<Capsule>,
    pub nonwrites: usize,
    pub shared_ids: usize,
    pub exact_retries: usize,
    pub changed_refused: usize,
    pub payload_bytes: u64,
}

fn capsule_for(
    o: &qoredb::TransactionOutcome,
    order: Option<BranchOrder>,
    intent: &str,
    scope: u8,
    position: u64,
) -> Capsule {
    let mut origin = [0u8; 40];
    let order = order.unwrap_or(BranchOrder { main: 0, serial: 0 });
    for (i, word) in [
        o.base.unwrap_or(0),
        o.checked_through,
        o.sequence.unwrap_or(0),
        order.main,
        order.serial,
    ]
    .into_iter()
    .enumerate()
    {
        origin[i * 8..i * 8 + 8].copy_from_slice(&word.to_le_bytes());
    }
    let (code, index) = match o.conflict {
        Some(Conflict::Condition { index }) => (1, index),
        Some(Conflict::Write { index }) => (2, index),
        None => (0, 0),
    };
    let mut conflict = [0u8; 5];
    conflict[0] = code;
    conflict[1..5].copy_from_slice(&u32::try_from(index).unwrap().to_le_bytes());
    Capsule {
        scope,
        name: map_name(&o.request_id, scope == 2).unwrap(),
        intent: intent_bytes(intent).unwrap(),
        origin,
        position,
        events: o.events,
        conflict,
    }
}

pub fn build(h: &mut history::History) -> Fixture {
    let mut payload_bytes = fixture::plaintext_logical_bytes(h);
    let (mut rows, mut nonwrites) = (Vec::with_capacity(107), 0);
    let (mut main_ids, mut side_ids) = (BTreeSet::new(), BTreeSet::new());
    for slots in fixture::submissions(h) {
        let mut found = None;
        for (slot, (_, entries)) in &slots {
            let scope = match *slot {
                64..=127 => 1u8,
                192..=255 => 2u8,
                _ => continue,
            };
            let (_, raw) = entries.iter().next().unwrap();
            let d: fixture::Decision = serde_json::from_str(raw).unwrap();
            let c = capsule_for(&d.outcome, d.order, &d.intent, scope, rows.len() as u64 + 1);
            nonwrites += usize::from(d.outcome.sequence.is_none());
            if scope == 1 {
                main_ids.insert(d.outcome.request_id.clone());
            } else {
                side_ids.insert(d.outcome.request_id.clone());
            }
            assert!(found.replace(c).is_none());
        }
        rows.push(found.expect("receipt capsule"));
    }
    assert_eq!(rows.len(), 52);
    assert_eq!(rows[51].name, map_name("rq/0036", false).unwrap());

    let tip = h.main.clone();
    let (mut exact_retries, mut changed_refused, mut extras) = (52, 52, 0);
    for n in 0..4096u32 {
        if extras == 55 {
            break;
        }
        let id = format!("xq/{n:04}");
        if shard(&map_name(&id, false).unwrap()) != HOT {
            continue;
        }
        let request = TransactionRequest {
            request_id: id,
            conditions: Vec::new(),
            mutations: vec![Mutation {
                entity: format!("z/{n}"),
                event_time: Some(i64::from(n)),
                operation: Operation::Put {
                    payload: format!("shoal-{n}"),
                },
            }],
        };
        let pin = h.store.pin(None).unwrap();
        let base = pin.sequence;
        let outcome = h.store.transact(pin, &request).unwrap();
        assert_eq!(outcome.status, TransactionStatus::Committed);
        payload_bytes += request.mutations[0].operation.payload().unwrap().len() as u64;
        let cut = Cut {
            store_id: tip.store_id,
            sequence: base,
        };
        assert_eq!(h.store.transact(cut, &request).unwrap(), outcome);
        let mut changed = request.clone();
        changed.mutations[0].operation = Operation::Put {
            payload: format!("changed-{n}"),
        };
        assert!(matches!(
            h.store.transact(cut, &changed),
            Err(Error::RequestConflict)
        ));
        let intent = fixture::intent(&tip, base, &request);
        rows.push(capsule_for(
            &outcome,
            None,
            &intent,
            1,
            rows.len() as u64 + 1,
        ));
        exact_retries += 1;
        changed_refused += 1;
        extras += 1;
    }
    assert_eq!((rows.len(), extras), (107, 55));
    Fixture {
        rows,
        nonwrites,
        shared_ids: main_ids.intersection(&side_ids).count(),
        exact_retries,
        changed_refused,
        payload_bytes,
    }
}
