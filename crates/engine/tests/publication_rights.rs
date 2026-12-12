//! Finite missing-owner experiment. See docs/research/publication-protocol.md.

#[path = "publication_rights/journal.rs"]
mod journal;
#[path = "publication_rights/protocol.rs"]
mod protocol;
#[path = "publication_rights/restart.rs"]
mod restart;

use std::collections::BTreeMap;

use journal::{Error, Journal, Kind, Receipt, Request};
use protocol::{DESIGNS, Design, Reachable, Site, Work, old_publish};

const NEW: [Request; 2] = [
    Request::new(3, Kind::Put, 42),
    Request::new(4, Kind::Delete, 0),
];

fn contenders(kind: Kind) -> [Request; 2] {
    [Request::new(1, kind, 10), Request::new(2, kind, 11)]
}

#[derive(Clone, Copy, Debug)]
struct World {
    choice: Option<usize>,
    acked: bool,
}

fn worlds() -> [World; 5] {
    [
        World {
            choice: None,
            acked: false,
        },
        World {
            choice: Some(0),
            acked: false,
        },
        World {
            choice: Some(0),
            acked: true,
        },
        World {
            choice: Some(1),
            acked: false,
        },
        World {
            choice: Some(1),
            acked: true,
        },
    ]
}

fn stage(design: Design, winner: Option<Request>) -> (Reachable, Work) {
    let mut reachable = Reachable::initial();
    let mut private = Journal::default();
    let mut work = Work::default();
    if let Some(req) = winner {
        let receipt = old_publish(design, &mut private, &mut reachable, req, &mut work).unwrap();
        assert_eq!(
            receipt,
            Receipt {
                id: req.id,
                position: 1
            }
        );
    }
    // Partition: do not pass this journal, the ACK bit or the old choice to B.
    drop(private);
    (reachable, work)
}

#[test]
fn missing_owner() {
    for design in DESIGNS {
        for kind in [Kind::Claim, Kind::Joint] {
            let prepared = contenders(kind);
            let mut classes = BTreeMap::<Vec<u8>, Vec<World>>::new();
            for world in worlds() {
                let winner = world.choice.map(|id| prepared[id]);
                let (mut reachable, old) = stage(design, winner);
                let mut new = Work::default();
                reachable.expire(design, &mut new);
                let observation = serde_json::to_vec(&reachable).unwrap();
                classes.entry(observation).or_default().push(world);
                let contender = prepared[usize::from(world.choice == Some(0))];
                let outcome = restart::exercise(design, &reachable, winner, contender, &mut new);
                println!(
                    "publication-case {}",
                    serde_json::json!({
                        "design":design, "shape":format!("{kind:?}"),
                        "prepared":prepared.map(Request::encode),
                        "winner":winner.map(|r| r.id), "delivered":world.acked,
                        "reachable":reachable, "old":old, "new":new, "outcome":outcome,
                    })
                );
            }
            let mut incompatible = 0;
            for class in classes.values() {
                let alternatives = [None, Some(0), Some(1)];
                let legal = alternatives
                    .iter()
                    .filter(|&&prefix| class.iter().all(|w| w.choice == prefix))
                    .count();
                let acked = class.iter().filter(|w| w.acked).count();
                let ack_compatible = alternatives
                    .iter()
                    .filter(|&&prefix| class.iter().all(|w| !w.acked || w.choice == prefix))
                    .count();
                if legal == 0 {
                    incompatible += 1;
                    assert_eq!((acked, ack_compatible), (2, 0));
                }
            }
            if design == Design::Private {
                assert_eq!((classes.len(), incompatible), (1, 1));
            } else {
                assert_eq!((classes.len(), incompatible), (3, 0));
            }
        }
    }
}

#[test]
fn delayed_epoch_one_request_races_takeover() {
    for design in DESIGNS {
        for kind in [Kind::Claim, Kind::Joint] {
            for req in contenders(kind) {
                for earlier in [true, false] {
                    let mut nodes = Reachable::initial();
                    let mut private = Journal::default();
                    let mut work = Work::default();
                    let mut deliver = |nodes: &mut Reachable| {
                        old_publish(design, &mut private, nodes, req, &mut Work::default())
                    };
                    let receipt = earlier.then(|| deliver(&mut nodes).unwrap());
                    nodes.expire(design, &mut work);
                    let first = nodes.publish(design, &NEW[..design.width()], &mut work);
                    if !earlier {
                        let sealed = nodes.clone();
                        assert_eq!(deliver(&mut nodes), Err(Error::Stale));
                        assert_eq!(sealed, nodes);
                    }
                    if design == Design::Private {
                        assert_eq!(first, Err(Error::Unavailable));
                        continue;
                    }
                    assert_eq!(first.unwrap()[0].position, 1 + usize::from(earlier));
                    if let Some(late_ack) = receipt {
                        let replay = nodes.publish(design, &[req], &mut work).unwrap();
                        assert_eq!(replay, [late_ack]);
                    }
                    let mut prefix = Vec::from_iter(earlier.then_some(req));
                    prefix.extend_from_slice(&NEW[..design.width()]);
                    assert_eq!(nodes.recover(design, &mut work).unwrap().feed, prefix);
                }
            }
        }
    }
}

#[test]
fn expired_or_missing_sources_are_not_empty_prefixes() {
    for design in DESIGNS {
        let (nodes, _) = stage(design, Some(contenders(Kind::Joint)[0]));
        if design.old_site() != Site::W {
            let mut too_soon = nodes.clone();
            assert_eq!(
                too_soon.publish(design, &NEW[..1], &mut Work::default()),
                Err(Error::Expiry)
            );
            assert_eq!(too_soon, nodes);
        }
        let mut missing = nodes.clone();
        missing.expired = true;
        missing.w = None;
        assert_blocked(design, missing);
        if design == Design::Mirror {
            let mut missing = nodes.clone();
            missing.expired = true;
            missing.b = None;
            assert_blocked(design, missing);
        }
    }
}

#[test]
fn mirror_import_is_atomic_and_self_contained() {
    let design = Design::Mirror;
    let [first, rival] = contenders(Kind::Joint);
    let (mut nodes, _) = stage(design, Some(first));
    let mut work = Work::default();
    nodes.expire(design, &mut work);
    let closed = nodes.clone();
    assert_eq!(
        nodes.publish(design, &[NEW[0], rival], &mut work),
        Err(Error::Predicate)
    );
    assert_eq!(nodes, closed);
    assert!(work.appends.is_empty());
    nodes.publish(design, &NEW, &mut work).unwrap();
    nodes.b = None;
    let recovered = nodes.recover(design, &mut work).unwrap();
    assert_eq!(recovered.feed, [first, NEW[0], NEW[1]]);
    assert_eq!(recovered.rows.secondary, Some(first.value));
    assert_eq!(
        nodes.publish(design, &[first], &mut work).unwrap()[0].position,
        1
    );
    assert_eq!(work.appends.len(), 1);
}

#[test]
fn mixed_authorities_cannot_overwrite_an_existing_prefix() {
    let (mut nodes, _) = stage(Design::Mirror, Some(contenders(Kind::Joint)[0]));
    nodes.expired = true;
    nodes.w.as_mut().unwrap().append(1, &NEW[..1]).unwrap();
    let before = nodes.clone();
    let mut work = Work::default();
    assert_eq!(
        nodes.publish(Design::Mirror, &NEW, &mut work),
        Err(Error::Corrupt)
    );
    assert_eq!(nodes, before);
    assert!(work.appends.is_empty());
}

fn assert_blocked(design: Design, mut nodes: Reachable) {
    let initial = nodes.clone();
    let mut work = Work::default();
    assert_eq!(nodes.recover(design, &mut work), Err(Error::Unavailable));
    assert_eq!(
        nodes.publish(design, &NEW[..1], &mut work),
        Err(Error::Unavailable)
    );
    assert!(work.appends.is_empty());
    assert_eq!(initial, nodes);
}

#[test]
fn incomplete_or_noncontiguous_frames_refuse() {
    let mut journal = Journal::default();
    journal.append(1, &NEW).unwrap();
    let mut short = journal.clone();
    short.0.pop();
    assert_eq!(short.reopen(), Err(Error::Corrupt));
    let mut gap = journal.clone();
    gap.0[15] = 1;
    assert_eq!(gap.reopen(), Err(Error::Corrupt));
    journal.append(2, &contenders(Kind::Joint)[..1]).unwrap();
    let at = journal.0.len();
    journal.append(2, &[Request::new(9, Kind::Put, 1)]).unwrap();
    journal.0[at + 7] = 1;
    assert_eq!(journal.reopen(), Err(Error::Corrupt));
}

#[test]
fn no_pair_can_straddle_the_window_or_publish_an_invalid_second_member() {
    let mut journal = Journal::default();
    assert_eq!(
        journal.append(1, &contenders(Kind::Claim)),
        Err(Error::Predicate)
    );
    assert!(journal.0.is_empty());
    let mut first = None;
    for id in 1..journal::LIMIT {
        let req = Request::new(id as u8 + 10, Kind::Put, id as u8);
        let receipts = journal.append(1, &[req]).unwrap();
        first.get_or_insert((req, receipts));
    }
    let before = journal.clone();
    assert_eq!(journal.append(2, &NEW), Err(Error::Full));
    assert_eq!(journal, before);
    journal.append(2, &NEW[..1]).unwrap();
    let full = journal.clone();
    assert_eq!(journal.append(2, &NEW[1..]), Err(Error::Full));
    let (req, receipt) = first.unwrap();
    assert_eq!(journal.append(2, &[req]).unwrap(), receipt);
    assert_eq!(journal, full);
    assert_eq!(journal.reopen().unwrap().feed.len(), journal::LIMIT);
}
