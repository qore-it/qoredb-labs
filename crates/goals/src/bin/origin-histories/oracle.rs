use super::history::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;

// Recompute the transcript serially without using the prepared index.
pub fn compare(cut: &Root, requests: &[Intent]) -> Vec<Receipt> {
    let mut values = Vec::<(u32, Put)>::new();
    let mut feed = vec![];
    let mut receipts = vec![];
    let mut erased = None;
    let mut policy = 0;
    for (i, r) in requests.iter().enumerate() {
        assert_eq!(r.at, 0);
        let position = i as u32 + 1;
        let invalid = r
            .empty
            .is_some_and(|(a, b)| values.iter().any(|(_, p)| a <= p.key && p.key < b));
        let verdict = if policy > r.at {
            Verdict::Policy
        } else if invalid {
            Verdict::Conflict
        } else if r.puts.is_empty() && r.erase.is_none() {
            Verdict::ReadOnly
        } else {
            Verdict::Commit
        };
        let mut events = vec![];
        if verdict == Verdict::Commit {
            for p in &r.puts {
                values.push((position, *p));
                events.push(Payload::Value(*p));
            }
            if r.erase.is_some() {
                erased = r.erase;
                policy = position;
            }
        }
        let receipt = Receipt {
            position,
            id: r.id,
            verdict,
            events: events.len(),
        };
        assert_eq!(cut.retry(r), Ok(Some(receipt)));
        let mut changed = r.clone();
        changed.puts.push(Put {
            key: 87,
            value: 99,
            time: 1,
        });
        assert_eq!(cut.retry(&changed), Err("mismatch"));
        receipts.push(receipt);
        if !events.is_empty() {
            feed.push(Transaction {
                position,
                id: r.id,
                events,
            });
        }
    }
    assert_eq!(cut.policy, policy);
    for tx in &mut feed {
        for p in &mut tx.events {
            if let Payload::Value(put) = p
                && Some(put.key) == erased
            {
                *p = Payload::Erased;
            }
        }
    }
    let keys: BTreeSet<u8> = values.iter().map(|v| v.1.key).chain([5, 7, 11]).collect();
    for at in 0..=cut.through {
        let tail: Vec<_> = feed.iter().filter(|x| x.position > at).cloned().collect();
        assert_eq!(cut.feed(at), tail);
        for &key in &keys {
            for time in [None, Some(4), Some(5), Some(30)] {
                let mut chosen: Option<Put> = None;
                for &(n, p) in &values {
                    if n > at || p.key != key {
                        continue;
                    }
                    if let Some(t) = time
                        && (p.time > t || chosen.is_some_and(|old| old.time > p.time))
                    {
                        continue;
                    }
                    chosen = Some(p);
                }
                let want = if Some(key) == erased {
                    Some(Payload::Erased)
                } else {
                    chosen.map(Payload::Value)
                };
                assert_eq!(cut.point(0, at, policy, key, time), Ok(want));
            }
        }
    }
    receipts
}

pub fn controls(roots: &[Root], requests: &[Intent]) -> Value {
    let root = &roots[48];
    let mut child = root.fork(&roots[2]).unwrap();
    assert_eq!(
        child.point(1, 49, 48, 1, None),
        Ok(Some(Payload::Value(requests[0].puts[0])))
    );
    assert_eq!(child.point(0, 49, 48, 1, None), Err("denied"));
    let mut private = Intent::new(900, 1, 31, 900);
    private.actor = 1;
    private.at = 49;
    assert_eq!(child.apply(&private).unwrap().verdict, Verdict::Commit);
    assert_eq!(
        child.feed(2).iter().map(|e| e.id).collect::<Vec<_>>(),
        [900]
    );
    assert_eq!(
        child.point(1, 50, 48, 1, None),
        Ok(Some(Payload::Value(private.puts[0])))
    );
    assert_eq!(
        root.point(0, 48, 48, 1, None),
        Ok(Some(Payload::Value(requests[5].puts[0])))
    );
    assert_eq!(
        root.point(0, 48, 48, 1, Some(30)),
        Ok(Some(Payload::Value(requests[4].puts[0])))
    );
    assert_eq!(root.point(0, 7, 0, 7, None), Err("stale"));
    assert_eq!(root.point(0, 7, 48, 7, None), Ok(Some(Payload::Erased)));
    assert_eq!(child.point(1, 2, 48, 7, None), Ok(Some(Payload::Erased)));
    assert_eq!(
        roots[7].point(0, 7, 0, 7, None),
        Ok(Some(Payload::Value(requests[6].puts[0])))
    );
    let mut other = roots[1].clone();
    let alternate = Intent::new(777, 10, 1, 777);
    other.apply(&alternate).unwrap();
    assert!(root.fork(&other).is_err());
    assert_eq!(roots[2].retry(&requests[2]), Ok(None));
    assert_eq!(
        roots[3].retry(&requests[2]).unwrap().unwrap().verdict,
        Verdict::Conflict
    );
    assert_eq!(
        roots[4].retry(&requests[3]).unwrap().unwrap().verdict,
        Verdict::ReadOnly
    );
    assert_eq!(roots[2].point(0, 2, 0, 11, None), Ok(None));
    assert_eq!(requests[2].empty, Some((10, 12)));
    let mut restart = root.clone();
    for r in requests {
        assert_eq!(restart.apply(r).unwrap(), root.retry(r).unwrap().unwrap());
    }
    assert_eq!(restart.through, 48);
    let mut divergent = roots[8].clone();
    let fresh = Intent::new(109, 1, 88, 777);
    assert_eq!(divergent.point(0, 9, 0, 1, None), Err("stale"));
    assert_eq!(divergent.retry(&requests[8]), Ok(None));
    divergent.apply(&fresh).unwrap();
    assert_ne!(divergent.feed(8), roots[9].feed(8));
    assert_eq!(divergent.retry(&requests[8]), Err("mismatch"));
    json!({"fork":2,"private":child.feed(2),"parent_tip":root.through,
        "erasure":root.feed(6)[0],"late":requests[5],"tie":requests[4],
        "aborted":root.retry(&requests[2]).unwrap(),"lost_reply_retries":48,
        "new_tail":divergent.feed(8),"discarded_tail":roots[9].feed(8)})
}

pub fn distinctions() -> Value {
    let orders = [[0u8, 1], [1, 0]];
    let lanes = orders
        .map(|order| [0, 1].map(|id| order.into_iter().filter(|v| *v == id).collect::<Vec<_>>()));
    assert_eq!(lanes[0], lanes[1]);
    let matches = orders.map(|order| order.as_slice() == lanes[0].concat());
    assert_eq!(matches, [true, false]);
    // The first fact is hidden. The other fourteen never change.
    let worlds = [false, true].map(|present| {
        let ready: Vec<_> = (0..15).map(|i| i != 0 || present).collect();
        (
            ready.iter().copied().take_while(|x| *x).count(),
            ready[1..].to_vec(),
        )
    });
    assert_eq!(worlds[0].1, worlds[1].1);
    assert_eq!((worlds[0].0, worlds[1].0), (0, 15));
    // An identical read can induce either external choice.
    let choices = [31, 32].map(|value| {
        let mut r = Root::default();
        let mut command = Intent::new(15, 1, 0, value);
        command.empty = Some((10, 12));
        let observation = command.empty;
        r.apply(&command).unwrap();
        (observation, r.feed(0))
    });
    assert_eq!(choices[0].0, choices[1].0);
    assert_ne!(choices[0].1, choices[1].1);
    json!({"orders":orders,"streams":lanes,"merge_matches":matches,"hole":worlds,"choices":choices})
}
