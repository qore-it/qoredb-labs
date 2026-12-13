//! Constructed catalog frames in the shape of a real replicated Batch publish.

mod merge;
mod paging;
mod push;

use crate::handoff::{Design, Fault, Phase, Pin, ROOT, Seal, State, Ticket};
use crate::{
    CommitRequest, Cut, Mutation, Operation, RecoveryMode, Store, StoreId, StoreOptions, VersionId,
};

use super::*;

const PROFILE: &str = "branches/quorum/v1";

fn put(entity: &str, time: Option<i64>, payload: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: time,
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

fn json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap()
}

fn state(domain: StoreId, checkpoint: u64, slot: u64, epoch: u64, commitment: &str) -> State {
    State {
        arm: Design::Batch,
        profile: Some(PROFILE.into()),
        pin: Pin {
            domain,
            epoch,
            group: slot,
            through: slot,
            checkpoint,
            commitment: commitment.into(),
        },
        last_left: 0,
        phase: Phase::Active,
    }
}

fn seal(domain: StoreId, checkpoint: u64, slot: u64, previous: &str) -> Seal {
    Seal {
        domain,
        arm: Design::Batch,
        epoch: 1,
        group: slot,
        first: slot,
        count: 1,
        previous: previous.into(),
        previous_left: slot.saturating_sub(1),
        commitment: format!("commitment/{checkpoint}"),
        objects: [Some(format!("object/{checkpoint}")), None],
        ordered: Some(vec![Ticket {
            slot: 0,
            id: 900 + slot,
            guard: None,
            keys: vec![3],
        }]),
    }
}

/// One publish at `checkpoint` for logical `slot`: sorted catalog entries and
/// index records, then the trailing control state.
fn publish(
    domain: StoreId,
    checkpoint: u64,
    slot: u64,
    previous: &str,
    writes: &[(u8, i64)],
) -> CommitRequest {
    let commitment = format!("commitment/{checkpoint}");
    let mut entries = vec![
        put("anchor/0", None, "{\"owner\":0,\"head\":1}"),
        put("directory/0", None, "{}"),
        put("block/0/0/base", None, "{}"),
    ];
    for (ordinal, &(key, time)) in writes.iter().enumerate() {
        entries.push(put(
            &format!("version/0/{key}"),
            Some(time),
            &json(&VersionId {
                transaction: slot,
                ordinal: ordinal as u16,
            }),
        ));
    }
    entries.push(put(&format!("id/{}", 900 + slot), None, &slot.to_string()));
    entries.push(put(
        &format!("seal/{slot}"),
        None,
        &json(&seal(domain, checkpoint, slot, previous)),
    ));
    entries.sort_by(|a, b| a.entity.cmp(&b.entity));
    entries.push(put(
        ROOT,
        None,
        &json(&state(domain, checkpoint, slot, 1, &commitment)),
    ));
    CommitRequest {
        request_id: format!("publish/{checkpoint}"),
        mutations: entries,
    }
}

/// Six durable checkpoints: bootstrap, a tag, then slots 1..=4.
///
///  slot 1 writes keys 3 and 4, and key 3 is rewritten at slots 2, 3 and 4.
fn fixture() -> (tempfile::TempDir, Store, Cut) {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::create_with_recovery(
        dir.path().join("catalog"),
        StoreOptions {
            cache_bytes: 1024 * 1024,
        },
        RecoveryMode::AllocatorSnapshot,
    )
    .unwrap();
    let domain = store.info().unwrap().store_id;
    let bootstrap = [
        vec![
            put("anchor/0", None, "{}"),
            put(ROOT, None, &json(&state(domain, 1, 0, 1, "genesis"))),
        ],
        vec![
            put("branches/v1/installed", None, "\"tag\""),
            put(ROOT, None, &json(&state(domain, 2, 0, 1, "genesis"))),
        ],
    ];
    for (index, mutations) in bootstrap.into_iter().enumerate() {
        let receipt = store
            .commit(&CommitRequest {
                request_id: format!("publish/{}", index + 1),
                mutations,
            })
            .unwrap();
        assert_eq!(receipt.sequence, index as u64 + 1);
    }
    let slots = [
        (3, 1, &[(3u8, 10i64), (4, 15)][..]),
        (4, 2, &[(3, 20)][..]),
        (5, 3, &[(3, 5)][..]),
        (6, 4, &[(3, 30)][..]),
    ];
    for (checkpoint, slot, writes) in slots {
        let previous = format!("commitment/{}", checkpoint - 1);
        let receipt = store
            .commit(&publish(domain, checkpoint, slot, &previous, writes))
            .unwrap();
        assert_eq!(receipt.sequence, checkpoint);
    }
    let base = store.pin(None).unwrap();
    (dir, store, base)
}

/// Append the next fresh checkpoint for `slot`, one position per row.
fn stage(tail: &mut Tail, domain: StoreId, slot: u64, writes: &[(u8, i64)]) -> u64 {
    let checkpoint = tail.base.sequence + tail.rows.len() as u64 + 1;
    let previous = format!("commitment/{}", checkpoint - 1);
    tail.push(publish(domain, checkpoint, slot, &previous, writes))
        .unwrap();
    checkpoint
}

fn reroot(request: &mut CommitRequest, mutate: impl FnOnce(&mut State)) {
    let index = request.mutations.len() - 1;
    let text = request.mutations[index]
        .operation
        .payload()
        .unwrap()
        .to_owned();
    let mut next: State = serde_json::from_str(&text).unwrap();
    mutate(&mut next);
    request.mutations[index] = put(ROOT, None, &json(&next));
}

fn reseal(request: &mut CommitRequest, mutate: impl FnOnce(&mut Seal)) {
    let index = request
        .mutations
        .iter()
        .position(|entry| entry.entity.starts_with(SEAL))
        .unwrap();
    let entity = request.mutations[index].entity.clone();
    let text = request.mutations[index]
        .operation
        .payload()
        .unwrap()
        .to_owned();
    let mut next: Seal = serde_json::from_str(&text).unwrap();
    mutate(&mut next);
    request.mutations[index] = put(&entity, None, &json(&next));
}

fn drop_entity(request: &mut CommitRequest, entity: &str) {
    request.mutations.retain(|entry| entry.entity != entity);
}

/// The index of an entity inside a frame, which is also its catalog ordinal.
fn ordinal(request: &CommitRequest, entity: &str) -> u16 {
    u16::try_from(
        request
            .mutations
            .iter()
            .position(|entry| entry.entity == entity)
            .unwrap(),
    )
    .unwrap()
}

fn measure(tail: &mut Tail) {
    tail.hits = 0;
    tail.examined = 0;
}

fn cut(base: Cut, sequence: u64) -> Cut {
    Cut {
        store_id: base.store_id,
        sequence,
    }
}

/// The standard suffix: checkpoints 7..10 over a durable base at 6.
///
///  slot 5 writes keys 3 and 4, slot 6 writes nothing, slot 7 rewrites key 3,
///  slot 8 writes key 9.
fn staged() -> (tempfile::TempDir, Store, Tail, Cut) {
    let (dir, store, base) = fixture();
    let domain = base.store_id;
    let mut tail = Tail::new(base);
    stage(&mut tail, domain, 5, &[(3, 40), (4, 35)]);
    stage(&mut tail, domain, 6, &[]);
    stage(&mut tail, domain, 7, &[(3, 30)]);
    stage(&mut tail, domain, 8, &[(9, 50)]);
    (dir, store, tail, base)
}

#[test]
fn a_suffix_is_exactly_the_frames_the_base_lacks() {
    let (_dir, _store, tail, base) = staged();
    assert_eq!(tail.base, base);
    assert_eq!(tail.base.sequence, 6);
    assert_eq!(tail.rows.len(), 4);
    for (offset, row) in tail.rows.iter().enumerate() {
        assert_eq!(
            row.request_id,
            format!("publish/{}", base.sequence + offset as u64 + 1)
        );
    }
    assert!(tail.objects.iter().all(Vec::is_empty));
    assert_eq!((tail.hits, tail.examined), (0, 0));
}
