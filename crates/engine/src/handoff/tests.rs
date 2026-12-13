use std::sync::{Arc, Mutex};

use super::*;
use owner::Owner;

#[derive(Clone)]
struct Pair {
    nodes: [Arc<Mutex<Owner>>; 2],
    down: Arc<Mutex<Option<Node>>>,
}

impl Transport for Pair {
    fn exchange(&self, node: Node, cmd: Call) -> Response {
        if *self.down.lock().unwrap() == Some(node) {
            return Err(Refusal::Unavailable);
        }
        self.nodes[usize::from(node == Node::B)]
            .lock()
            .unwrap()
            .handle(cmd)
    }
}

fn each(test: impl Fn(Publisher<Pair>, Pair, &Path)) {
    for design in [Design::Batch, Design::Frontier] {
        let dir = tempfile::tempdir().unwrap();
        let pair = Pair {
            nodes: ["a", "b"]
                .map(|id| Arc::new(Mutex::new(Owner::create(&dir.path().join(id)).unwrap()))),
            down: Arc::default(),
        };
        let path = dir.path().join("catalog");
        let publisher = Publisher::create(&path, design, 0, pair.clone()).unwrap();
        test(publisher, pair, &path);
    }
}

fn intent(id: u64, key: u8) -> Intent {
    Intent {
        id,
        guard: None,
        changes: vec![Change {
            key,
            time: id as i64,
            value: Some("10".into()),
        }],
    }
}

#[test]
fn individual_receipts_survive_movement_and_group_order_is_not_directory_order() {
    each(|mut p, pair, path| {
        let domain = p.pin().domain;
        let items = vec![intent(7, 190), intent(3, 1)];
        let group = p.publish(domain, 1, items.clone()).unwrap();
        let stored = p
            .catalog
            .feed(
                p.catalog.pin(None).unwrap(),
                1,
                crate::PageLimits::default(),
            )
            .unwrap();
        let names: Vec<_> = stored.items[0]
            .events
            .iter()
            .map(|e| e.entity.as_str())
            .collect();
        assert_eq!(
            names,
            ["id/3", "id/7", "key/1", "key/190", "seal/1", "publication"]
        );
        let seal = p.seal(1).unwrap();
        assert_eq!(seal.ordered.is_some(), p.state.arm == Design::Batch);
        p.start_move().unwrap();
        assert!(p.advance_move().unwrap());
        drop(p);
        *pair.down.lock().unwrap() = Some(Node::A);
        let mut p = Publisher::recover(path, pair).unwrap();
        assert_eq!(p.group(1).unwrap(), group);
        let head = p.pin();
        for (i, item) in items.iter().enumerate() {
            let got = p.receipt(domain, item).unwrap().unwrap();
            assert_eq!(
                (got.store_id, got.sequence, got.events),
                (domain, i as u64 + 1, 1)
            );
        }
        let mut altered = items[0].clone();
        altered.changes[0].time += 1;
        assert_eq!(p.receipt(domain, &altered), Err(Fault::Mismatch));
        let mut foreign = domain;
        foreign.0[0] ^= 1;
        assert_eq!(p.receipt(foreign, &items[0]), Err(Fault::Scope));
        assert_eq!(p.receipt(domain, &intent(50, 120)), Ok(None));
        assert_eq!(p.pin(), head);
    });
}

#[test]
fn a_changed_pointer_or_an_earlier_member_invalidates_the_guard() {
    each(|mut p, _, _| {
        let domain = p.pin().domain;
        p.publish(domain, 1, vec![intent(1, 128)]).unwrap();
        let mut guarded = intent(4, 11);
        guarded.guard = Some(Guard {
            pin: p.pin(),
            pointer: 128,
            start: 10,
        });
        assert_eq!(
            p.publish(domain, 1, vec![intent(2, 10), guarded.clone()]),
            Err(Fault::Conflict)
        );
        assert_eq!(p.pin().group, 1);
        p.publish(domain, 1, vec![intent(3, 128)]).unwrap();
        assert_eq!(p.publish(domain, 1, vec![guarded]), Err(Fault::Conflict));
        assert_eq!(p.pin().group, 2);
        assert_eq!(p.read(&p.pin(), 10, None), Ok(None));
    });
}

#[test]
fn partial_staging_never_authorizes_a_replay_or_a_false_absence() {
    each(|mut p, pair, path| {
        let prior = p.pin();
        *pair.down.lock().unwrap() = Some(Node::B);
        let group = vec![intent(1, 1), intent(2, 128)];
        assert_eq!(
            p.publish(prior.domain, 1, group.clone()),
            Err(Fault::Unavailable)
        );
        assert_eq!(p.pin(), prior);
        drop(p);
        let mut p = Publisher::recover(path, pair.clone()).unwrap();
        assert_eq!(p.receipt(prior.domain, &group[0]), Ok(None));
        *pair.down.lock().unwrap() = None;
        let got = p.publish(prior.domain, 1, group).unwrap();
        *pair.down.lock().unwrap() = Some(Node::B);
        assert_eq!(p.read(&p.pin(), 1, None), Err(Fault::Unavailable));
        drop(p);
        assert!(matches!(
            Publisher::recover(path, pair.clone()),
            Err(Fault::Unavailable)
        ));
        *pair.down.lock().unwrap() = None;
        let mut p = Publisher::recover(path, pair).unwrap();
        assert_eq!(p.group(1), Ok(got));
    });
}

#[test]
fn an_interrupted_fence_blocks_new_publication_until_recovered() {
    each(|mut p, pair, path| {
        let domain = p.pin().domain;
        p.publish(domain, 1, vec![intent(1, 5)]).unwrap();
        let pinned = p.pin();
        p.start_move().unwrap();
        *pair.down.lock().unwrap() = Some(Node::B);
        assert_eq!(p.advance_move(), Err(Fault::Unavailable));
        assert_eq!(p.state.phase, Phase::Ready);
        assert_eq!(p.publish(domain, 1, vec![intent(2, 5)]), Err(Fault::Scope));
        assert_eq!(
            pair.exchange(
                Node::A,
                Call::Put {
                    epoch: 1,
                    objects: vec!["late".into()]
                }
            ),
            Err(Refusal::Stale)
        );
        drop(p);
        *pair.down.lock().unwrap() = None;
        let mut p = Publisher::recover(path, pair.clone()).unwrap();
        assert_eq!(p.pin().epoch, 2);
        *pair.down.lock().unwrap() = Some(Node::A);
        assert_eq!(p.read(&pinned, 5, None).unwrap().unwrap().position, 1);
        assert_eq!(p.publish(domain, 2, vec![intent(2, 5)]).unwrap().first, 2);
    });
}

#[test]
fn rejection_does_not_depend_only_on_the_fragment_hash() {
    each(|mut p, _, _| {
        let mut joint = intent(1, 1);
        joint.changes.push(intent(2, 140).changes.pop().unwrap());
        let group = p
            .publish(p.pin().domain, 1, vec![joint, intent(3, 2)])
            .unwrap();
        let mut seal = p.seal(1).unwrap();
        let mut load = || {
            std::array::from_fn(|route| {
                let text = p
                    .fetch(node(1, route), seal.objects[route].as_ref().unwrap())
                    .unwrap();
                Some(serde_json::from_str::<Fragment>(&text).unwrap())
            })
        };
        assert_eq!(replay::assemble(&seal, load()), Ok(group));
        let mut wrong = load();
        wrong[0].as_mut().unwrap().values.reverse();
        assert_eq!(replay::assemble(&seal, wrong), Err(Fault::Corrupt));
        let mut missing = load();
        missing[1] = None;
        assert_eq!(replay::assemble(&seal, missing), Err(Fault::Corrupt));
        if seal.arm == Design::Frontier {
            let mut b = load();
            b[1].as_mut().unwrap().tickets.as_mut().unwrap()[0].id += 1;
            assert_eq!(replay::assemble(&seal, b), Err(Fault::Corrupt));
            let mut b = load();
            b[1].as_mut().unwrap().tickets.as_mut().unwrap().clear();
            assert_eq!(replay::assemble(&seal, b), Err(Fault::Corrupt));
        } else {
            seal.ordered.as_mut().unwrap().reverse();
            assert_eq!(replay::assemble(&seal, load()), Err(Fault::Corrupt));
        }
    });
}

#[test]
fn a_long_move_checkpoints_the_base_and_the_delta_without_expanding_recovery() {
    each(|mut p, pair, path| {
        let domain = p.pin().domain;
        for i in 1..=9 {
            p.publish(domain, 1, vec![intent(i, 5)]).unwrap();
        }
        let pinned = p.pin();
        p.take_work();
        p.start_move().unwrap();
        let work = p.take_work();
        assert_eq!((work.puts, work.fences, work.closes), (8, 0, 1));
        for i in 10..=18 {
            assert_eq!(p.publish(domain, 1, vec![intent(i, 5)]).unwrap().first, i);
        }
        drop(p);
        let mut p = Publisher::recover(path, pair.clone()).unwrap();
        assert_eq!(p.take_work().decoded, 1);
        assert!(!p.advance_move().unwrap());
        assert_eq!(p.take_work().puts, 1);
        assert!(!p.advance_move().unwrap());
        assert_eq!(p.take_work().puts, 8);
        drop(p);
        let mut p = Publisher::recover(path, pair.clone()).unwrap();
        assert_eq!(p.take_work().decoded, 1);
        assert!(p.advance_move().unwrap());
        assert_eq!(p.take_work().puts, 1);
        *pair.down.lock().unwrap() = Some(Node::A);
        assert_eq!(p.read(&pinned, 5, None).unwrap().unwrap().position, 9);
        for i in 1..=18 {
            assert_eq!(p.group(i).unwrap().items, vec![intent(i, 5)]);
        }
    });
}
