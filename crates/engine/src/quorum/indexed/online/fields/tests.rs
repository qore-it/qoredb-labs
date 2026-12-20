use super::*;
use crate::quorum::tests::{TestNet, fixture};

fn applied(f: impl FnOnce(&mut Replica, Packet, Packet)) {
    fixture(|cfg, mut net, _| {
        net.mask = 3;
        for node in &net.peers[..2] {
            let mut voter = node.lock().unwrap();
            voter.use_closure(Closure::Carry).unwrap();
            voter.enable_online_index(Serving::Fields).unwrap();
        }
        let mut l = Leader::elect_layout(
            cfg,
            1,
            net.clone(),
            QuorumLayout {
                slices: true,
                joined: false,
            },
        )
        .unwrap();
        let view = |l: &Leader<TestNet>| {
            let Answer::View(v) = l.read(0, Read::View(0, None)).unwrap() else {
                panic!()
            };
            v
        };
        let old = view(&l);
        let inputs = (0..8u8)
            .map(|k| {
                let mut t = l.begin(0, 0, 1 + u64::from(k)).unwrap();
                for (id, text) in [
                    "é🧊\\\"\n,\"key\":77,\"writes\":[",
                    "é🧊\\\"\n,\"key\":77,\"writes\":[",
                    "",
                    "\0\t\\",
                ]
                .iter()
                .enumerate()
                {
                    t.put(4 * k + id as u8, -1, text).unwrap();
                }
                t
            })
            .collect::<Vec<_>>();
        let cut = l.prepare_cut(CutMode::InlineSeal, &inputs).unwrap();
        assert!(net.peers[0].lock().unwrap().audit_fields().is_err());
        l.publish_cut(cut).unwrap();
        let end = view(&l);
        let packet = |call| Packet {
            member: 0,
            term: 1,
            config: cfg,
            call,
        };
        let point = packet(Call::Observe(
            l.head().clone(),
            0,
            end.clone(),
            0,
            Select::Latest,
        ));
        let follow = packet(Call::Read(
            l.head().clone(),
            0,
            Read::Follow(old, end, WIDTH),
        ));
        let mut node = net.peers[0].lock().unwrap();
        assert_eq!(node.audit_fields().unwrap()[0].len(), 32);
        f(&mut node, point, follow)
    });
}

#[test]
fn escaped_edit_wire_is_identical_to_the_materialized_answer() {
    applied(|node, point, follow| {
        let mut calls = vec![follow, point.clone()];
        for (k, s) in [
            (2, Select::Latest),
            (99, Select::Latest),
            (0, Select::Effective(-2)),
            (0, Select::Effective(-1)),
        ] {
            let mut packet = point.clone();
            let Call::Observe(h, a, v, _, _) = packet.call else {
                panic!()
            };
            packet.call = Call::Read(h, a, Read::Point(v, k, s));
            calls.push(packet);
        }
        for packet in calls {
            let (wire, _) = node.read_wire(packet.clone()).unwrap();
            let live = node.online.take();
            let expected = node.handle(packet);
            node.online = live;
            assert!(expected.value.is_ok());
            assert_eq!(wire, encode(&expected).unwrap());
        }
        let mut stale = point.clone();
        stale.term += 1;
        let mut foreign = point.clone();
        foreign.config.generation += 1;
        let mut misdirected = point;
        misdirected.member = 1;
        for packet in [stale, foreign, misdirected] {
            let (wire, _) = node.read_wire(packet).unwrap();
            let response: Response = serde_json::from_str(&wire).unwrap();
            assert!(response.fenced());
        }
    });
}

#[test]
fn missing_changed_or_retargeted_identical_edits_fence_the_voter() {
    for fault in 0..6 {
        applied(|node, point, follow| {
            let w = &mut node.online.as_mut().unwrap().selected[0];
            let table = w.fields.as_mut().unwrap();
            match fault {
                0 => table[0].start = table[1].start,
                1 => w.record.bytes[PAGE + usize::from(table[0].start) + 10] ^= 1,
                2 => w.record.bytes.truncate(PAGE),
                3 => {
                    table.remove(0);
                }
                4 => table.swap(0, 1),
                _ => {
                    node.online.as_mut().unwrap().keys.remove(&0);
                }
            }
            if fault < 5 {
                assert!(node.audit_fields().is_err());
            }
            let (wire, _) = node
                .read_wire(if fault == 3 || fault == 4 {
                    follow
                } else {
                    point.clone()
                })
                .unwrap();
            let response: Response = serde_json::from_str(&wire).unwrap();
            assert!(matches!(response.value, Err(Failure::Corrupt)));
            assert!(matches!(
                node.handle(point).value,
                Err(Failure::Unavailable)
            ));
        });
    }
}
