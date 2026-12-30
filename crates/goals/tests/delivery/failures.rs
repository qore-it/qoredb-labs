use super::*;
use serde_json::Value;

#[derive(Clone, Debug, Eq, PartialEq)]
enum Effect {
    Balance(u32),
    Rejected(u32),
    Insert(u32),
    Unrelated,
}

fn answer(effect: &Effect, local: &[(u64, Effect)]) -> bool {
    match effect {
        Effect::Balance(n) => local.last().is_some_and(|(_, e)| e == &Effect::Balance(*n)),
        Effect::Rejected(id) => local.iter().any(|(_, e)| e == &Effect::Rejected(*id)),
        Effect::Insert(_) => !local
            .iter()
            .any(|(_, e)| matches!(e, Effect::Insert(k) if (40..56).contains(k))),
        Effect::Unrelated => unreachable!(),
    }
}

#[test]
fn silence_is_ambiguous_and_an_incomplete_publisher_can_lie() {
    for effect in [
        Effect::Balance(17),
        Effect::Rejected(23),
        Effect::Insert(41),
    ] {
        let mut observations = Vec::new();
        for affects in [false, true] {
            let (mut router, mut owners) = Router::start(2).unwrap();
            let base = router.publish(vec![(0, Effect::Balance(10))]).unwrap();
            let ack = owners[0].apply(&base[0]).unwrap();
            router.confirm(&ack).unwrap();
            let local = owners[0]
                .view(&router.grant(), &router.fence())
                .unwrap()
                .to_vec();
            observations.push(local.clone());
            let mut changes = vec![(1, Effect::Unrelated)];
            if affects {
                changes.push((0, effect.clone()));
            }
            let posts = router.publish(changes).unwrap();
            let g = router.grant();
            let f = router.fence();
            let pre = owners[0].view(&g, &f);
            assert_eq!(pre.is_ok(), !affects);
            let old = answer(&effect, &local);
            if affects {
                owners[0].apply(&posts[0]).unwrap();
                let actual = owners[0].view(&g, &f).unwrap();
                assert_ne!(answer(&effect, actual), old);
            } else {
                // If the publisher had incorrectly omitted the affecting
                // owner, its genuine grant here would protect the wrong value.
                assert_eq!(answer(&effect, pre.unwrap()), old);
            }
        }
        assert_eq!(observations[0], observations[1]);
    }
}

#[test]
fn a_pin_survives_growth_not_revocation() {
    let (mut r, mut owners) = Router::start(2).unwrap();
    let first = r.publish(vec![(0, 12)]).unwrap();
    let pin = r.grant();
    let old = r.fence();
    let second = r.publish(vec![(0, 27), (1, 31)]).unwrap();
    let fence = r.fence();
    assert!(owners[0].apply(&second[0]).is_err());
    assert!(owners[0].apply(&second[1]).is_err());
    assert!(owners[0].pinned(&pin, &fence).is_err());
    let a = owners[0].apply(&first[0]).unwrap();
    assert!(!r.confirm(&a).unwrap());
    assert_eq!(r.grant().exceptions(), 2);
    let b = owners[0].apply(&second[0]).unwrap();
    assert!(r.confirm(&b).unwrap());
    assert!(!r.confirm(&b).unwrap());
    assert!(!r.confirm(&a).unwrap());
    owners[0].apply(&first[0]).unwrap();
    assert_eq!(owners[0].pinned(&pin, &fence).unwrap(), [(1, 12)]);
    assert!(owners[0].view(&pin, &old).is_err());
    assert!(owners[0].view(&pin, &fence).is_err());
    assert!(owners[0].marked(&r.marker(1).unwrap(), &fence).is_err());

    let grant = r.grant();
    assert_eq!(owners[0].view(&grant, &fence).unwrap(), [(1, 12), (2, 27)]);
    assert!(owners[1].view(&grant, &fence).is_err());
    assert!(r.checkpoint(&owners).is_err());
    r.permission(false).unwrap();
    assert!(owners[0].view(&grant, &fence).is_err());
    assert!(owners[0].pinned(&pin, &r.fence()).is_err());
    assert!(owners[0].view(&r.grant(), &r.fence()).is_err());
    r.permission(true).unwrap();
    assert!(owners[0].view(&grant, &r.fence()).is_err());
    assert_eq!(owners[0].view(&r.grant(), &r.fence()).unwrap().len(), 2);
}

#[test]
fn reject_foreign_or_partial_routing_without_advancing() {
    let (mut r, mut owners) = Router::start(2).unwrap();
    let (mut other, mut foreign) = Router::start(2).unwrap();
    let grant = r.grant();
    assert!(r.publish::<u8>(vec![]).is_err());
    assert!(r.publish(vec![(0, 1), (0, 2)]).is_err());
    assert!(r.publish(vec![(0, 1), (2, 2)]).is_err());
    assert!(owners[0].view(&grant, &r.fence()).unwrap().is_empty());
    let post = other.publish(vec![(0, 21)]).unwrap();
    assert!(owners[0].apply(&post[0]).is_err());
    assert!(r.confirm(&foreign[0].apply(&post[0]).unwrap()).is_err());
    assert!(owners[0].view(&other.grant(), &r.fence()).is_err());
    let first = r.publish(vec![(0, 7)]).unwrap();
    assert_eq!(first[0].position(), 1);
}

fn installed() -> (Router, Vec<Owner<u8>>, Checkpoint<u8>) {
    let (mut r, mut owners) = Router::start(P).unwrap();
    for step in 1..=8 {
        for post in r.publish(effects(1 << (step % P), step)).unwrap() {
            let receipt = owners[usize::from(post.owner())].apply(&post).unwrap();
            assert!(r.confirm(&receipt).unwrap());
        }
    }
    let base = r.checkpoint(&owners).unwrap();
    (r, owners, base)
}

pub(super) fn restarts() -> Value {
    let (mut cases, mut refusals, mut ready, mut replayed, mut mounted) = (0, 0, 0, 0, 0);
    for width in 0..=8 {
        for withheld in 0..P {
            for phase in 0..3 {
                let (mut r, mut owners, base) = installed();
                let mut batches = Vec::new();
                let mut late = None;
                let mut expected: Vec<_> = owners
                    .iter()
                    .map(|o| o.view(&r.grant(), &r.fence()).unwrap().to_vec())
                    .collect();
                for i in 0..width {
                    let mask = [7, 1, 6, 4][i % 4];
                    let step = effects(mask, i + 9);
                    for &(id, value) in &step {
                        expected[usize::from(id)].push(((i + 9) as u64, value));
                    }
                    let batch = r.publish(step).unwrap();
                    for post in &batch {
                        let j = usize::from(post.owner());
                        if j != withheld || phase > 0 {
                            let receipt = owners[j].apply(post).unwrap();
                            if j != withheld || phase == 2 {
                                r.confirm(&receipt).unwrap();
                            }
                            late = Some(receipt);
                        }
                    }
                    batches.push(batch);
                }
                let old = r.fence();
                let stale = r.grant();
                let boundary = r.fence_off();
                assert!(owners[withheld].view(&stale, &old).is_err());
                let Recovered {
                    mut router,
                    owners: mut restored,
                    replay,
                    mounted_effects,
                } = boundary.recover(base, &batches).unwrap();
                assert_eq!(mounted_effects, 8);
                mounted += mounted_effects;
                assert_eq!(width, replay.len());
                replayed += replay.len();
                // Opening a new generation does not renew permission.
                assert!(restored[0].view(&router.grant(), &router.fence()).is_err());
                router.permission(true).unwrap();
                let g = router.grant();
                let live = router.fence();
                assert!(restored[0].view(&stale, &live).is_err());
                assert!(owners[0].view(&g, &live).is_err());
                if let Some(old_ack) = late {
                    assert!(router.confirm(&old_ack).is_err());
                }
                if let Some(batch) = batches.first() {
                    assert!(restored[0].apply(&batch[0]).is_err());
                }
                for post in replay.iter().flatten() {
                    let j = usize::from(post.owner());
                    if j != withheld {
                        router.confirm(&restored[j].apply(post).unwrap()).unwrap();
                    }
                }
                for (i, o) in restored.iter().enumerate() {
                    let view = o.view(&g, &live);
                    if i == withheld && width > 0 {
                        assert!(view.is_err());
                        refusals += 1;
                    } else {
                        assert_eq!(view.unwrap(), expected[i]);
                        ready += 1;
                    }
                }
                for post in replay
                    .iter()
                    .flatten()
                    .filter(|p| usize::from(p.owner()) == withheld)
                {
                    let receipt = restored[withheld].apply(post).unwrap();
                    router.confirm(&receipt).unwrap();
                }
                assert_eq!(router.grant().exceptions(), 0);
                assert_eq!(
                    restored[withheld].view(&g, &live).unwrap(),
                    expected[withheld]
                );
                assert!(router.checkpoint(&restored).is_ok());
                cases += 1;
            }
        }
    }
    assert_eq!((cases, refusals, ready), (81, 72, 171));
    json!({"cases":cases,"mounted_effects":mounted,"tail_positions":replayed,
        "ready_during_loss":ready,"refused_during_loss":refusals})
}

#[test]
fn reject_unavailable_or_ambiguous_takeover() {
    for fault in 0..8 {
        let (mut r, _, base) = installed();
        let (mut other, _, foreign) = installed();
        let width = if fault == 0 { 9 } else { 8 };
        let mut tail: Vec<_> = (1..=width)
            .map(|i| r.publish(effects(7, i + 8)).unwrap())
            .collect();
        let mut start = base;
        match fault {
            0 => {} // all nine are present; still over the recovery bound
            1 => {
                tail.pop();
            }
            2 => {
                tail.remove(0);
            }
            3 => {
                tail.swap(0, 1);
            }
            4 => {
                tail[0].pop();
            }
            5 => {
                start = foreign;
            }
            6 => {
                tail[0] = other.publish(effects(7, 9)).unwrap();
            }
            _ => {
                tail[2][1] = tail[2][0].clone();
            }
        }
        let error = r.fence_off().recover(start, &tail).err().unwrap();
        let reason = match fault {
            0..=2 | 5 => "wrong base or missing or excessive replay",
            3 | 4 | 6 => "unavailable or misdirected decision",
            _ => "invalid or duplicate destination",
        };
        assert_eq!(error, reason);
    }
}
