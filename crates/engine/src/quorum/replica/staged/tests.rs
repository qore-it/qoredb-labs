use super::*;
use crate::quorum::replica::prepared::tests::{case, transactions};

#[test]
fn abandoning_an_unselected_batch_consumes_storage_but_not_request_ids() {
    let (temp, cfg, peers) = case();
    let leader = Leader::elect(cfg, 1, &peers).unwrap();
    let txs = transactions(&leader, 8);
    let ledger = || {
        peers
            .nodes
            .iter()
            .map(|n| n.lock().unwrap().snapshot().unwrap().ledger)
            .sum::<u64>()
    };
    let before = ledger();
    drop(leader.stage_intents(&txs).unwrap());
    let growth = ledger() - before;
    let charged = peers
        .nodes
        .iter()
        .map(|n| n.lock().unwrap().intent_io().written_bytes)
        .sum::<u64>();
    assert!(growth > 0 && charged > 0);
    assert_eq!(leader.head().slot, 0);
    drop(peers);
    let resumed = crate::quorum::replica::prepared::tests::open(&temp.path().join("db"), cfg);
    let mut fresh = Leader::elect(cfg, 2, &resumed).unwrap();
    assert_eq!(fresh.head().slot, 0);
    let mut replacement = fresh.begin(0, 0, txs[0].id()).unwrap();
    replacement.put(1, 17, "not the staged write").unwrap();
    let result = fresh.certify(Mode::Ordered, &[replacement]).unwrap();
    assert_eq!(result.reused, [false]);
    assert_eq!(result.outcomes[0].receipt.sequence, 1);
    assert_eq!(result.outcomes[0].verdict, Verdict::Committed);
    eprintln!(
        "abandoned eight inputs on three voters: {charged} input bytes, {growth} ledger frame bytes"
    );
}

#[test]
fn corruption_before_a_vote_or_after_an_ack_cannot_supply_a_different_transcript() {
    for chosen in [false, true] {
        let (temp, cfg, peers) = case();
        let mut leader = Leader::elect(cfg, 1, &peers).unwrap();
        let requests = transactions(&leader, 8);
        let staged = leader.stage_intents(&requests).unwrap();
        if chosen {
            leader.order_intents(&[&staged]).unwrap();
        }
        let key = address(&requests[3].input).unwrap();
        let mut voter = peers.nodes[0].lock().unwrap();
        voter
            .ledger
            .commit(&CommitRequest {
                request_id: "test/change".into(),
                mutations: vec![row(format!("input/{key}"), &requests[0].input).unwrap()],
            })
            .unwrap();
        drop(voter);
        if !chosen {
            assert_eq!(leader.order_intents(&[&staged]), Err(Failure::Corrupt));
            assert!(
                peers
                    .nodes
                    .iter()
                    .all(|r| r.lock().unwrap().state.accepted.is_none())
            );
        } else {
            drop(peers);
            assert!(matches!(
                Replica::open(&temp.path().join("db/0"), cfg, 0),
                Err(Failure::Corrupt)
            ));
        }
    }
}

#[test]
fn even_a_consistently_rehashed_vote_cannot_invent_a_verdict() {
    let (_temp, cfg, peers) = case();
    let leader = Leader::elect(cfg, 1, &peers).unwrap();
    let requests = transactions(&leader, 5);
    leader.stage_intents(&requests).unwrap();
    let mut tip = leader.head().clone();
    let mut claims = Vec::new();
    for t in &requests {
        let verdict = Verdict::Committed;
        claims.push((address(&t.input).unwrap(), verdict));
        tip = tip
            .advance(&Command {
                actor: t.input.actor,
                request: t.input.request(verdict),
            })
            .unwrap();
    }
    let mut voter = peers.nodes[0].lock().unwrap();
    assert!(matches!(
        voter.vote_inputs(leader.head().clone(), &tip, &claims),
        Err(Failure::Corrupt)
    ));
    assert!(voter.state.accepted.is_none());
    assert_eq!(voter.work.votes, 0);
}
