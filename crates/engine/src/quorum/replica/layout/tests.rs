use super::*;
use crate::quorum::tests::fixture;

#[test]
fn a_changed_or_missing_vote_fails_reopen_even_with_valid_slice_hashes() {
    for fault in 0..4 {
        fixture(|cfg, net, root| {
            for node in net.peers.iter() {
                node.lock().unwrap().use_closure(Closure::Carry).unwrap();
            }
            let mut l = Leader::elect_layout(
                cfg,
                1,
                net.clone(),
                QuorumLayout {
                    slices: true,
                    joined: true,
                },
            )
            .unwrap();
            let group: Vec<_> = (0u8..8)
                .map(|k| {
                    let mut t = l.begin(0, 0, u64::from(k) + 1).unwrap();
                    t.put(k, 10, "vote").unwrap();
                    t
                })
                .collect();
            let cut = l.prepare_cut(CutMode::InlineSeal, &group).unwrap();
            l.publish_cut(cut).unwrap();
            let mut node = net.peers[0].lock().unwrap();
            node.flush_projection().unwrap();
            let head = node.head_at(8).unwrap();
            let original = node.vote_value(&head).unwrap();
            let other = node.vote_value(&node.head_at(7).unwrap()).unwrap();
            assert!(original.starts_with("Q69:C:") && original != other);
            let operation = match fault {
                0 => Operation::Delete {
                    reason: "unavailable".into(),
                },
                1 => Operation::Put { payload: other },
                2 => Operation::Put {
                    payload: original.replacen("Q69:C:", "Q69:F:", 1),
                },
                _ => Operation::Put {
                    payload: original + " ",
                },
            };
            node.ledger
                .commit(&CommitRequest {
                    request_id: "bad-vote".into(),
                    mutations: vec![Mutation {
                        entity: format!("vote/{}", head.digest),
                        event_time: None,
                        operation,
                    }],
                })
                .unwrap();
            drop(node);
            drop(l);
            drop(net);
            assert!(matches!(
                Replica::open(&root.join("0"), cfg, 0),
                Err(Failure::Corrupt)
            ));
        });
    }
}
