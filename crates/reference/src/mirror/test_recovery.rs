use super::*;
use qoredb::{CommitRequest, Mutation, Operation};

use super::super::{RootState, SlotMeta, ViewRecord};

/// A crash after durable delivery commits but before the new seal leaves a
/// forward prefix. Reopening must ignore it and catch-up must reuse it.
#[test]
fn interrupted_advance_is_recovered_from_its_durable_prefix() {
    let cluster = Cluster::new();
    let mut leader = cluster.leader(1);
    let root = view(&leader, 0, 0);
    commit(
        &mut leader,
        0,
        root,
        Action::Fork { child: 1, owner: 1 },
        901,
    );
    let branch = view(&leader, 1, 1);
    commit(
        &mut leader,
        1,
        branch,
        update(vec![put(1, 10, "red first")]),
        902,
    );
    let first = view(&leader, 1, 1);
    let dir = cluster._dir.path().join("mirror-recovery");
    let mut mirror = create(&dir, &leader, 1, &first, 1);
    let first_record = ViewRecord {
        view: first.clone(),
        local: mirror.views[mirror.current].local,
    };
    let first_deliveries = mirror.deliveries;
    let first_keys: Vec<u8> = mirror.keys.iter().copied().collect();
    let counters = (
        mirror.counters.packs.get(),
        mirror.counters.moves.get(),
        mirror.counters.audited.get(),
        mirror.counters.writes.get(),
    );
    let cursors = (mirror.pack_cursor, mirror.move_cursor, mirror.audit_cursor);

    let branch = view(&leader, 1, 1);
    commit(
        &mut leader,
        1,
        branch,
        update(vec![put(2, 11, "red second"), put(3, 12, "blue second")]),
        903,
    );
    let second = view(&leader, 1, 1);
    mirror.advance(&leader, &second, &RuleCompression).unwrap();
    assert_eq!(mirror.len(), first_deliveries as usize + 1);

    // Revert only the seal, leaving the committed delivery prefix in place.
    let head = mirror.stats().unwrap()["local_head"].as_u64().unwrap();
    let local = head + 1;
    let root = RootState {
        version: 1,
        format: 1,
        branch: 1,
        actor: 1,
        views: vec![first_record.clone()],
        current: 0,
        deliveries: first_deliveries,
        pack_cursor: cursors.0,
        move_cursor: cursors.1,
        audit_cursor: cursors.2,
        packs: counters.0,
        moves: counters.1,
        audited: counters.2,
        writes: counters.3,
    };
    let slot = SlotMeta {
        local,
        unit: 0,
        position: first.cut.through,
        branch: 1,
        request: 0,
        docs: Vec::new(),
    };
    let put = |entity: &str, payload: String| Mutation {
        entity: entity.to_owned(),
        event_time: None,
        operation: Operation::Put { payload },
    };
    let request = CommitRequest {
        request_id: format!("mirror/{local}"),
        mutations: vec![
            put("b/root", serde_json::to_string(&root).unwrap()),
            put("b/keys/1", serde_json::to_string(&first_keys).unwrap()),
            put(
                &format!("b/m/1/{local:020}"),
                serde_json::to_string(&slot).unwrap(),
            ),
            put(
                &format!("a/m/1/{local:020}"),
                serde_json::to_string(&SlotMeta { unit: 1, ..slot }).unwrap(),
            ),
        ],
    };
    mirror
        .store
        .commit_with_policy(&request, &RuleCompression)
        .unwrap();
    drop(mirror);

    let mut recovered = Mirror::open(&dir, &leader, 1).unwrap();
    assert_eq!(recovered.len(), first_deliveries as usize);
    recovered
        .advance(&leader, &second, &RuleCompression)
        .unwrap();
    assert_eq!(recovered.len(), first_deliveries as usize + 1);
    assert!(
        recovered.stats().unwrap()["work"]["reused_slots"]
            .as_u64()
            .unwrap()
            >= 1,
        "the durable prefix must be reused, not duplicated"
    );
    compare_point(&recovered, &leader, 1, &second, 2, Select::Latest);
    compare_point(&recovered, &leader, 1, &second, 1, Select::Oldest);
    compare_hits(
        &recovered,
        &leader,
        1,
        &second,
        &query(Select::All, 0, 8, None),
    );
    recovered.verify(&leader).unwrap();
}
