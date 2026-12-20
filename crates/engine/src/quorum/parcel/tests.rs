use super::*;
use crate::quorum::tests::{TestNet, fixture};
use std::thread;

fn offer<N: Network>(cfg: Config, l: &Leader<N>, term: u64) -> Packet {
    let mut tx = l.begin(0, 0, 70).unwrap();
    tx.put(1, 1, "parcel").unwrap();
    Packet {
        config: cfg,
        term,
        member: 0,
        call: Call::Offer(l.head().clone(), CutMode::InlineSeal, vec![tx.input]),
    }
}

#[test]
fn cancel_does_not_free_or_revive_a_delayed_copy() {
    fixture(|cfg, net, _| {
        let l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let mut s = Source::new().unwrap();
        let p = offer(cfg, &l, 1);
        let (_, notices) = s.stage(&p).unwrap();
        let (old, data) = s.copy(&notices[1]).unwrap();
        assert_eq!(s.retire(&notices[1], false), Err(Failure::Stale));
        s.cancel();
        assert_eq!(s.receive(&old, &data).unwrap_err(), Failure::Stale);
        assert_eq!(s.copy(&notices[2]).unwrap_err(), Failure::Stale);
        for notice in &notices {
            assert!(matches!(s.stage(&p), Err(Failure::Unavailable)));
            s.retire(notice, false).unwrap();
            assert_eq!(s.retire(notice, false), Err(Failure::Stale));
        }
        let (_, fresh) = s.stage(&p).unwrap();
        assert_ne!(notices[1], fresh[1]);
        assert_eq!(s.receive(&old, &data).unwrap_err(), Failure::Stale);
        assert_eq!(s.retire(&notices[0], false), Err(Failure::Stale));
        let (header, bytes) = s.copy(&fresh[1]).unwrap();
        assert_eq!(bytes, data);
        assert_eq!(s.receive(&header, &bytes).unwrap().member, 1);
        assert_eq!(s.receive(&header, &bytes).unwrap_err(), Failure::Stale);
        s.retire(&fresh[1], true).unwrap();
        s.abort_completed().unwrap();
        s.available().unwrap();
    });
}

#[test]
fn rejects_changed_envelope_body_and_oversize_before_dispatch() {
    fixture(|cfg, net, _| {
        let l = Leader::elect(cfg, 1, net).unwrap();
        let mut s = Source::new().unwrap();
        let mut p = offer(cfg, &l, 1);
        let (_, grants) = s.stage(&p).unwrap();
        for i in [0, 4, 6, 8, 24, 32, 40, 48, 56, 64, 72, 103] {
            let mut bad = grants[0];
            bad[i] ^= 8;
            assert!(s.copy(&bad).is_err());
        }
        let mut bad = grants[0];
        bad[5] = 255;
        assert!(s.copy(&bad).is_err());
        let (header, mut data) = s.copy(&grants[0]).unwrap();
        assert!(s.copy(&grants[0]).is_err());
        assert_eq!(
            s.receive(&header, &data[1..]).unwrap_err(),
            Failure::Corrupt
        );
        data[2] ^= 1;
        assert_eq!(s.receive(&header, &data).unwrap_err(), Failure::Corrupt);
        s.abort_completed().unwrap();
        if let Call::Offer(head, _, _) = &mut p.call {
            head.digest = "a".repeat(BODY_LIMIT);
        }
        assert!(matches!(s.stage(&p), Err(Failure::Limit)));
        s.available().unwrap();
    });
}

#[test]
fn newer_term_refuses_materialized_old_offer() {
    fixture(|cfg, net, _| {
        let l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let mut s = Source::new().unwrap();
        let (_, notices) = s.stage(&offer(cfg, &l, 1)).unwrap();
        let (pedigree, data) = s.copy(&notices[0]).unwrap();
        let now = Leader::elect(cfg, 2, net.clone()).unwrap();
        let p = s.receive(&pedigree, &data).unwrap();
        assert!(net.send(0, &p).unwrap().fenced());
        assert_eq!(now.head(), l.head());
        s.retire(&notices[0], true).unwrap();
    });
}

#[derive(Default)]
struct Seen {
    ask: u8,
    transfers: Mutex<Vec<Transfer>>,
}
impl Observer for Seen {
    fn requests(&self, id: u8, _: &[u8; 104]) -> bool {
        self.ask & (1 << id) != 0
    }
    fn record(&self, t: Transfer) {
        self.transfers.lock().unwrap().push(t);
    }
}

#[test]
fn missing_pull_is_not_a_vote_or_a_permanent_claim() {
    fixture(|cfg, net, _| {
        thread::scope(|scope| {
            let sink = Seen::default();
            let c = Courier::new(Resident::new(scope, &net).unwrap(), Mode::Fetch, &sink).unwrap();
            let l = Leader::elect(cfg, 1, c).unwrap();
            let group = [l.begin(0, 0, 40).unwrap()];
            for _ in 0..2 {
                assert!(matches!(
                    l.prepare_cut(CutMode::InlineSeal, &group),
                    Err(Failure::NoQuorum)
                ));
                assert_eq!(l.begin(0, 0, 41).unwrap().view().cut.through, 0);
            }
        })
    });
}

#[test]
fn early_loss_and_same_term_policy_change_reject_old_cut() {
    fixture(|cfg, net, _| {
        for node in net.peers.iter() {
            node.lock().unwrap().use_closure(Closure::Carry).unwrap();
        }
        thread::scope(|scope| {
            let sink = Seen {
                ask: 2,
                ..Seen::default()
            };
            let c = Courier::new(Resident::new(scope, &net).unwrap(), Mode::Fetch, &sink).unwrap();
            let mut l = Leader::elect(cfg, 1, c).unwrap();
            let mut tx = l.begin(0, 0, 99).unwrap();
            tx.put(2, 1, "hidden").unwrap();
            let base = tx.view().clone();
            let hold = l.prepare_cut(CutMode::InlineSeal, &[tx]).unwrap();
            let command = Command {
                actor: 0,
                request: Request {
                    id: 7,
                    base,
                    action: branches::Action::Policy(branches::Rule::Deny(2, true)),
                },
            };
            l.commit(&command).unwrap();
            assert_eq!(l.publish_cut(hold), Err(Failure::Stale));
            let mut next = l.begin(0, 0, 100).unwrap();
            assert_eq!(
                l.point(&mut next, 2, Select::Latest),
                Err(Failure::Rejected(branches::Error::Forbidden))
            );
            let seen = sink.transfers.lock().unwrap();
            let offer = seen.iter().find(|x| x.body_bytes > 0).unwrap();
            assert_eq!((offer.requested, offer.copied, offer.retired), (2, 3, 7));
            assert!(seen.windows(2).all(|two| two[0].sequence < two[1].sequence));
        })
    });
}

struct Captured {
    inner: TestNet,
    packets: Mutex<Vec<Packet>>,
}
impl Network for Captured {
    fn send(&self, id: u8, packet: &Packet) -> Option<Response> {
        self.packets.lock().unwrap().push(packet.clone());
        self.inner.send(id, packet)
    }
}

struct Ordered {
    events: Mutex<Vec<&'static str>>,
    transfers: Mutex<Vec<Transfer>>,
}
impl Default for Ordered {
    fn default() -> Self {
        Self {
            events: Mutex::new(vec![]),
            transfers: Mutex::new(vec![]),
        }
    }
}
impl Observer for Ordered {
    fn requests(&self, _: u8, _: &[u8; 104]) -> bool {
        self.events.lock().unwrap().push("requests");
        true
    }
    fn missed(&self, _: &Packet) {
        self.events.lock().unwrap().push("missed");
    }
    fn record(&self, transfer: Transfer) {
        self.events.lock().unwrap().push("record");
        self.transfers.lock().unwrap().push(transfer);
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn manual_body(
    head: &Head,
    inputs: &[crate::handoff::branches::tx::Input],
) -> (Vec<u8>, String, [u8; 32]) {
    let raw: Vec<Vec<u8>> = inputs
        .iter()
        .map(|input| {
            serde_json::to_value(input)
                .and_then(|value| serde_json::to_vec(&value))
                .unwrap()
        })
        .collect();
    let mut lengths = [0u16; MAX_TAIL as usize];
    let mut data = Vec::new();
    for (len, slice) in lengths.iter_mut().zip(&raw) {
        *len = u16::try_from(slice.len()).unwrap();
        data.extend_from_slice(slice);
    }
    let mut padded = data.clone();
    padded.resize(data.len().next_multiple_of(4096), 0);
    let stamp = hex(&Sha256::digest(&padded));
    let head_json = serde_json::to_value(head)
        .and_then(|value| serde_json::to_vec(&value))
        .unwrap();
    let mut body = Vec::new();
    body.extend_from_slice(b"Q73S");
    body.extend_from_slice(&(head_json.len() as u16).to_be_bytes());
    body.extend_from_slice(&head_json);
    for len in lengths {
        body.extend_from_slice(&len.to_be_bytes());
    }
    body.extend_from_slice(stamp.as_bytes());
    body.extend_from_slice(&data);
    let digest: [u8; 32] = Sha256::digest(&body).into();
    (body, stamp, digest)
}

fn slices_inputs<N: Network>(l: &Leader<N>) -> (Vec<crate::handoff::branches::tx::Input>, Head) {
    let mut inputs = vec![];
    let values = [
        "parcel:\"quote\" slash:\\ newline:\n unicode:é",
        "second",
        "third",
        "fourth",
        "fifth",
        "sixth",
        "seventh",
        "eighth",
    ];
    for (i, value) in values.into_iter().enumerate() {
        let mut tx = l.begin(0, 0, 300 + i as u64).unwrap();
        tx.put((i + 1) as u8, 5, value).unwrap();
        inputs.push(tx.input);
    }
    (inputs, l.head().clone())
}

#[test]
fn addressed_push_slices_reconstructs_and_binds_contact_and_missing_member() {
    fixture(|cfg, net, _| {
        let l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let (inputs, head) = slices_inputs(&l);
        let (body, stamp, body_digest) = manual_body(&head, &inputs);
        let frame = crate::quorum::indexed::Slices::encode(&inputs).unwrap();
        let (_, held) = frame.clone().verify(cfg.domain).unwrap();
        let packet = Packet {
            config: cfg,
            term: 1,
            member: 0,
            call: Call::Slices(head.clone(), Box::new(frame)),
        };
        let capture = Captured {
            inner: TestNet {
                mask: 3,
                ..net.clone()
            },
            packets: Mutex::new(vec![]),
        };
        let sink = Ordered::default();
        thread::scope(|scope| {
            let courier =
                Courier::new_addressed(Resident::new(scope, &capture).unwrap(), Mode::Push, &sink)
                    .unwrap();
            let replies = courier.broadcast(&[0, 1, 2], packet.clone()).unwrap();
            assert_eq!(replies.len(), 3);
            assert!(replies[2].is_none());
            assert!(replies[0].is_some() && replies[1].is_some());
            let events = sink.events.lock().unwrap().clone();
            assert_eq!(events, vec!["record"]);
            let transfers = sink.transfers.lock().unwrap();
            assert_eq!(transfers.len(), 1);
            let t = &transfers[0];
            assert_eq!((t.copied, t.requested, t.retired), (6, 0, 7));
            assert_eq!(t.body_bytes, body.len());
            assert_eq!(t.body_sha256, Some(body_digest));
            assert!(t.session != 0 && t.sequence != 0);
            let mut transcript = Sha256::new();
            for member in 0u8..3 {
                let mut header =
                    super::compact::header(&packet, member, t.session, t.sequence, 5).unwrap();
                if member == 0 {
                    header[4] = 6;
                }
                transcript.update(header);
                transcript.update((body.len() as u64).to_be_bytes());
                transcript.update(body_digest);
            }
            let expected: [u8; 32] = transcript.finalize().into();
            assert_eq!(t.digest, expected);
            let packets = capture.packets.lock().unwrap();
            assert_eq!(packets.len(), 3);
            let mut ptrs = vec![];
            let mut members = vec![];
            for p in packets.iter() {
                members.push(p.member);
                let Call::Slices(seen_head, slices) = &p.call else {
                    panic!("expected slices")
                };
                assert_eq!(seen_head, &head);
                let (_, verified) = (**slices).clone().verify(cfg.domain).unwrap();
                assert_eq!(verified.stamp(), stamp);
                for i in 0..8 {
                    assert_eq!(verified.input(i), held.input(i));
                    assert_eq!(
                        verified.input(i).0.as_ptr() == held.input(i).0.as_ptr(),
                        p.member == 0
                    );
                }
                ptrs.push(verified.input(0).0.as_ptr() as usize);
            }
            assert!(ptrs.iter().collect::<std::collections::BTreeSet<_>>().len() == 3);
            members.sort();
            assert_eq!(members, vec![0, 1, 2]);
        });
    });
}

#[test]
fn addressed_slices_require_push_and_abort_cleanly_on_failure() {
    fixture(|cfg, net, _| {
        let l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let (inputs, head) = slices_inputs(&l);
        let frame = crate::quorum::indexed::Slices::encode(&inputs).unwrap();
        let good = Packet {
            config: cfg,
            term: 1,
            member: 0,
            call: Call::Slices(head.clone(), Box::new(frame.clone())),
        };
        let capture = Captured {
            inner: net.clone(),
            packets: Mutex::new(vec![]),
        };
        let sink = Ordered::default();
        thread::scope(|scope| {
            let resident = || Resident::new(scope, &capture).unwrap();
            assert!(matches!(
                Courier::new_addressed(resident(), Mode::Fetch, &sink),
                Err(Failure::Invalid)
            ));
            let courier = Courier::new_addressed(resident(), Mode::Push, &sink).unwrap();
            let mut oversized = good.clone();
            if let Call::Slices(h, _) = &mut oversized.call {
                h.digest = "a".repeat(BODY_LIMIT);
            }
            assert!(matches!(
                courier.broadcast(&[0, 1, 2], oversized),
                Err(Failure::Limit)
            ));
            let data: String = inputs
                .iter()
                .map(|input| {
                    serde_json::to_value(input)
                        .and_then(|v| serde_json::to_vec(&v))
                        .map(|b| String::from_utf8(b).unwrap())
                        .unwrap()
                })
                .collect();
            let raw: Vec<Vec<u8>> = inputs
                .iter()
                .map(|input| {
                    serde_json::to_value(input)
                        .and_then(|v| serde_json::to_vec(&v))
                        .unwrap()
                })
                .collect();
            let lengths: Vec<u16> = raw
                .iter()
                .map(|b| u16::try_from(b.len()).unwrap())
                .collect();
            let broken: crate::quorum::indexed::Slices = serde_json::from_str(&format!(
                "{{\"lengths\":{},\"stamp\":{},\"data\":{}}}",
                serde_json::to_string(&lengths).unwrap(),
                serde_json::to_string(&"0".repeat(64)).unwrap(),
                serde_json::to_string(&data).unwrap()
            ))
            .unwrap();
            let bad = Packet {
                config: cfg,
                term: 1,
                member: 0,
                call: Call::Slices(head.clone(), Box::new(broken)),
            };
            assert!(matches!(
                courier.broadcast(&[0, 1, 2], bad),
                Err(Failure::Corrupt)
            ));
            assert!(courier.broadcast(&[0, 1, 2], good).is_ok());
        });
    });
}

#[test]
fn non_addressed_courier_keeps_slices_on_default_broadcast() {
    fixture(|cfg, net, _| {
        let l = Leader::elect(cfg, 1, net.clone()).unwrap();
        let (inputs, head) = slices_inputs(&l);
        let frame = crate::quorum::indexed::Slices::encode(&inputs).unwrap();
        let packet = Packet {
            config: cfg,
            term: 1,
            member: 0,
            call: Call::Slices(head, Box::new(frame)),
        };
        let capture = Captured {
            inner: net.clone(),
            packets: Mutex::new(vec![]),
        };
        let sink = Ordered::default();
        thread::scope(|scope| {
            let courier =
                Courier::new(Resident::new(scope, &capture).unwrap(), Mode::Push, &sink).unwrap();
            let replies = courier.broadcast(&[0, 1, 2], packet).unwrap();
            assert_eq!(replies.len(), 3);
            assert!(sink.transfers.lock().unwrap().is_empty());
            assert!(sink.events.lock().unwrap().is_empty());
            assert_eq!(capture.packets.lock().unwrap().len(), 3);
        });
    });
}
