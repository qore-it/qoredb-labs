use super::*;
use qoredb::StoreInfo;
use qoredb::handoff::Work;
use serde::Serialize;

#[derive(Serialize)]
struct Step {
    position: u64,
    key: u8,
    ack_us: u64,
    write: IndexWork,
    publisher: Work,
    search_us: Vec<u64>,
    search_probes: u64,
    search_candidates: u64,
    fetched_groups: u64,
    fetched_fragments: u64,
}

fn frames(start: &[StoreInfo; 3], end: &[StoreInfo; 3]) -> u64 {
    start
        .iter()
        .zip(end)
        .map(|(a, b)| {
            assert_eq!(a.store_id, b.store_id);
            b.stored_frame_bytes - a.stored_frame_bytes
        })
        .sum()
}

pub(super) fn measure(plan: Plan, children: u32, keys: u8, reads: u64) {
    let cluster = Cluster::new(plan);
    let client = &cluster.client;
    let mut oracle = Oracle::new();
    let empty = cluster.stores();
    let seed = Request {
        id: 1,
        base: client.view(0),
        action: Action::Update(
            (0..6)
                .map(|key| doc(key, 10, &format!("red blue seed{key}")))
                .collect(),
        ),
    };
    let t = Instant::now();
    let committed = client.commit(&seed);
    let setup_us = micros(t);
    oracle.accept(committed.sequence, &seed);
    let root = client.view(0);
    let seeded = cluster.stores();
    let mut fork_us = vec![];
    let mut fork_blocks = 0;
    for b in 1..=children {
        let req = Request {
            id: u64::from(b) + 1,
            base: root.clone(),
            action: Action::Fork { child: b, owner: b },
        };
        let t = Instant::now();
        let fork = client.run(Call::Commit(0, req.clone()));
        fork_us.push(micros(t));
        let Reply::Receipt(r) = fork.result.unwrap() else {
            panic!()
        };
        oracle.accept(r.sequence, &req);
        fork_blocks += fork.index.blocks;
        assert_eq!((fork.index.probes, fork.index.rows), (0, 0));
    }
    assert_eq!(fork_blocks, 0);
    let before = cluster.stores();
    let mut steps = vec![];
    let query = red();
    for i in 0..6u8 {
        let key = i % keys;
        let req = Request {
            id: 100 + u64::from(i),
            base: client.view(1),
            action: Action::Update(vec![doc(
                key,
                100 + i64::from(i),
                &format!("red blue now{i}"),
            )]),
        };
        let t = Instant::now();
        let written = client.run(Call::Commit(1, req.clone()));
        let ack_us = micros(t);
        let Reply::Receipt(r) = written.result.unwrap() else {
            panic!()
        };
        oracle.accept(r.sequence, &req);
        let current = client.view(1);
        assert_eq!(current.cut.through, oracle.through());
        assert_eq!(written.index.blocks, 1);
        let want = oracle.page(&current, &query);
        assert_eq!(want.len(), 6);
        let mut step = Step {
            position: r.sequence,
            key,
            ack_us,
            write: written.index,
            publisher: written.publisher,
            search_us: vec![],
            search_probes: 0,
            search_candidates: 0,
            fetched_groups: 0,
            fetched_fragments: 0,
        };
        for _ in 0..reads {
            let call = Call::Page(1, current.clone(), query.clone(), None, 8);
            let t = Instant::now();
            let response = client.run(call);
            step.search_us.push(micros(t));
            let Reply::Hits(page) = response.result.unwrap() else {
                panic!()
            };
            assert_eq!(page.view, current);
            assert!(page.next.is_none());
            assert_eq!(page.items, want);
            assert!((1..=2).contains(&response.index.probes));
            step.search_probes += response.index.probes;
            step.search_candidates += response.index.candidates;
            step.fetched_groups += response.index.fetched_groups;
            step.fetched_fragments += response.publisher.gets;
        }
        steps.push(step);
    }
    let after = cluster.stores();
    assert_eq!(after[0].head - before[0].head, 6);
    assert_eq!(after[0].events - before[0].events, 42);
    let growth = frames(&before, &after);
    for sibling in (0..=children).filter(|&b| b != 1) {
        let view = client.view(sibling);
        let page = client.page(&view, &query, None, 8);
        assert_eq!(page.items, oracle.page(&view, &query));
        assert!(page.items.iter().all(|h| h.doc.id.transaction == 1));
    }
    let max_ack = steps.iter().map(|s| s.ack_us).max().unwrap();
    let max_query = *steps.iter().flat_map(|s| &s.search_us).max().unwrap();
    let pass = growth <= 4 * 1024 * 1024 && max_ack <= 250_000 && max_query <= 250_000;
    println!(
        "branch-cell {}",
        serde_json::json!({
            "plan":plan,"children":children,"keys":keys,"reads":reads,"steps":steps,
            "setup_us":setup_us,"fork_us":fork_us,"fork_blocks":fork_blocks,
            "setup_frames":frames(&empty,&seeded),"fork_frames":frames(&seeded,&before),
            "before":before,"after":after,"frames":growth,"max_ack":max_ack,"max_query":max_query,
            "pass":pass,
        })
    );
}
