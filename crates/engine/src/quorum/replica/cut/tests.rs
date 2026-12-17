use super::*;
use crate::quorum::replica::prepared::tests::{case, transactions};
use CutMode::{InlineSeal, ReferenceSeal};

fn replace(node: &mut Replica, entity: String, t: &Transaction) {
    node.ledger
        .commit(&CommitRequest {
            request_id: "test/overwritten".into(),
            mutations: vec![row(entity, &t.input).unwrap()],
        })
        .unwrap();
}

fn item(txs: &[Transaction], index: usize) -> String {
    let keys: Vec<_> = txs.iter().map(|t| address(&t.input).unwrap()).collect();
    format!("input/{}/{}", digest(&encode(&keys).unwrap()), keys[index])
}

#[test]
fn an_intersecting_deposit_does_not_change_the_earlier_frame() {
    let (_tmp, cfg, peers) = case();
    for node in &peers.nodes {
        node.lock().unwrap().use_closure(Closure::Carry).unwrap();
    }
    let mut l = Leader::elect(cfg, 1, &peers).unwrap();
    let inputs = transactions(&l, 8);
    l.prepare_cut(ReferenceSeal, &inputs).unwrap();
    l.prepare_cut(CutMode::Reference, &inputs[1..]).unwrap();
    let before = peers.nodes[0].lock().unwrap().ledger_cut().unwrap();
    let held = l.prepare_cut(ReferenceSeal, &inputs).unwrap();
    assert_eq!(peers.nodes[0].lock().unwrap().ledger_cut().unwrap(), before);
    l.stage_intents(&inputs[..3]).unwrap();
    assert_eq!(l.publish_cut(held).unwrap().outcomes.len(), 8);
    assert_eq!(l.head().slot, 8);
}

#[test]
fn replacing_a_staged_body_before_the_vote_destroys_its_eligibility() {
    let (_tmp, cfg, peers) = case();
    for node in &peers.nodes {
        node.lock().unwrap().use_closure(Closure::Carry).unwrap();
    }
    let mut leader = Leader::elect(cfg, 1, &peers).unwrap();
    let inputs = transactions(&leader, 8);
    let prepared = leader.prepare_cut(ReferenceSeal, &inputs).unwrap();
    for node in &peers.nodes {
        replace(&mut node.lock().unwrap(), item(&inputs, 2), &inputs[0]);
    }
    assert_eq!(leader.publish_cut(prepared), Err(Failure::Unknown));
    for node in &peers.nodes {
        let n = node.lock().unwrap();
        assert!(n.state.accepted.is_none());
        assert_eq!(n.work.votes, 0);
        assert!(n.failed);
    }
}

#[test]
fn a_seal_never_outlives_its_actual_vote_or_its_input() {
    for (mode, damage) in [
        (InlineSeal, "vote"),
        (ReferenceSeal, "vote"),
        (ReferenceSeal, "input"),
        (InlineSeal, "status"),
    ] {
        let (_tmp, cfg, peers) = case();
        for node in &peers.nodes {
            node.lock().unwrap().use_closure(Closure::Carry).unwrap();
        }
        let leader = Leader::elect(cfg, 1, &peers).unwrap();
        let tx = transactions(&leader, 8);
        let _prepared = leader.prepare_cut(mode, &tx).unwrap();
        let mut voter = peers.nodes[0].lock().unwrap();
        let id = voter
            .survey
            .as_ref()
            .unwrap()
            .stock
            .as_ref()
            .unwrap()
            .name
            .clone();
        let send = |n: &mut Replica, call| {
            n.handle(Packet {
                member: 0,
                term: 1,
                config: cfg,
                call,
            })
            .value
        };
        let Value::Certified(tip, _) =
            send(&mut voter, Call::Publish(leader.head().clone(), id)).unwrap()
        else {
            panic!()
        };
        assert_eq!(voter.view.applied().0.through, 0);
        assert!(matches!(
            send(&mut voter, Call::LearnRun(tip.clone(), [0, 0])),
            Err(Failure::Stale)
        ));
        let target = match damage {
            "input" => item(&tx, 4),
            "vote" => format!(
                "vote/{}",
                voter
                    .state
                    .accepted
                    .as_ref()
                    .unwrap()
                    .prefix
                    .as_ref()
                    .unwrap()[2]
                    .digest
            ),
            _ => STATUS.to_owned(),
        };
        replace(&mut voter, target, &tx[5]);
        assert!(send(&mut voter, Call::LearnRun(tip, [0, 1])).is_err());
        assert_eq!(voter.view.applied().0.through, 0);
        assert_eq!(voter.work.learned, 0);
        assert!(voter.failed);
    }
}

#[test]
fn raw_commitment_reconstruction_rejects_changed_content_envelopes_and_tags() {
    let (_tmp, cfg, peers) = case();
    let leader = Leader::elect(cfg, 1, &peers).unwrap();
    let tx = transactions(&leader, 2);
    let input = &tx[0].input;
    let command = Command {
        actor: input.actor,
        request: input.command_request(Verdict::Committed, true),
    };
    let head = leader.head();
    let expected = head.advance(&command).unwrap();
    assert_eq!(
        expected,
        head.advance_link(&address(input).unwrap(), Verdict::Committed)
            .unwrap()
    );
    let mut changed = command.clone();
    changed.actor = 22;
    assert_eq!(head.advance(&changed), Err(Failure::Corrupt));
    changed = command.clone();
    changed.request.id += 1;
    assert_eq!(head.advance(&changed), Err(Failure::Corrupt));
    for variant in [
        input.request(Verdict::Committed),
        input.command_request(Verdict::Exists, true),
        tx[1].input.command_request(Verdict::Committed, true),
    ] {
        assert_ne!(
            head.advance(&Command {
                actor: 0,
                request: variant
            })
            .unwrap(),
            expected
        );
    }
}
