//! Replay the guarded store on selective streams; no change to engine authority.
#[path = "crossbar/history.rs"]
mod history;
#[path = "selective/projection.rs"]
mod projection;

use history::History;
use projection::*;
use qoredb::{BranchCut, Selector, TransactionStatus};
use qoredb_goals::{
    canonical::sha256_hex,
    synthesis::delivery::{Owner, Router},
};
use serde::Serialize;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/selective-delivery-protocol.md");
type Changes = Vec<(u16, Payload)>;
type Prefix = Vec<(u64, Payload)>;

fn submissions(h: &History) -> Vec<Changes> {
    let mut schedule = vec![];
    for (tip, items, feed) in [
        (&h.main, &h.main_items, &h.main_feed),
        (&h.side, &h.side_items, &h.side_feed),
    ] {
        let mut groups = feed.iter();
        for item in items {
            let mut buckets: BTreeMap<u16, Payload> = BTreeMap::new();
            // In this fixture main non-writes immediately follow main
            // 2, 4 or 32 with no intervening private decision.
            let order = item.order.map_or_else(
                || {
                    (
                        item.outcome
                            .sequence
                            .unwrap_or(item.outcome.checked_through),
                        0,
                    )
                },
                |o| (o.main, o.serial),
            );
            if let Some(seq) = item.outcome.sequence {
                let tx = groups.next().unwrap();
                assert_eq!(tx.request_id, item.id);
                assert_eq!(tx.sequence, seq);
                assert_eq!((tx.order.main, tx.order.serial), order);
                for v in &tx.events {
                    buckets
                        .entry(entity_owner(&v.version.entity))
                        .or_default()
                        .push(Effect::Event(v.clone()));
                }
            }
            let id = receipt_owner(&tip.branch, &item.id);
            let receipt = Decision {
                branch: tip.branch_id,
                outcome: item.outcome.clone(),
                order: item.order,
                intent: intent(tip, item.base, &item.request),
            };
            buckets
                .entry(id)
                .or_default()
                .push(Effect::Outcome(receipt));
            schedule.push((order, buckets.into_iter().collect::<Changes>()));
        }
        assert!(groups.next().is_none());
    }
    schedule.sort_by_key(|(order, _)| *order);
    let mut main = 0;
    for ((observed, serial), _) in &schedule {
        if *serial == 0 {
            main = *observed;
        } else {
            assert_eq!(main, *observed);
        }
    }
    schedule.into_iter().map(|(_, batch)| batch).collect()
}

#[derive(Default, Serialize)]
struct Checks {
    points: usize,
    hits: usize,
    inherited: usize,
    deletes: usize,
    outcomes: usize,
    conflicts: usize,
    read_only: usize,
    misses: usize,
    ranges: usize,
    invalidations: usize,
    baseline_contacts: usize,
    missing_owner_refused: usize,
    incomplete_queries_refused: usize,
    incomplete_ranges_refused: usize,
    broken_links: usize,
    unaffected: usize,
    complete_before_return: usize,
    complete_after_return: usize,
    recovery_posts: usize,
    misrouted_misses: usize,
    stale_fences_refused: usize,
}

fn compare(h: &History, view: &mut View<'_>, checks: &mut Checks) {
    let keys = h
        .main_feed
        .iter()
        .chain(&h.side_feed)
        .flat_map(|t| &t.events)
        .map(|v| v.version.entity.as_str())
        .chain(["not-recorded"])
        .collect::<BTreeSet<_>>();
    let ids = h
        .main_items
        .iter()
        .chain(&h.side_items)
        .map(|i| i.id.as_str())
        .chain(["not-recorded"])
        .collect::<BTreeSet<_>>();
    for tip in [&h.main, &h.side] {
        let feed = h.store.branch_feed(tip, 0, Default::default()).unwrap();
        assert!(feed.next.is_none());
        for seq in 0..=tip.sequence {
            let cut = h.store.branch_pin(&tip.branch, Some(seq)).unwrap();
            for &key in &keys {
                let expected = h.store.branch_point(&cut, key, Selector::Latest).unwrap();
                let v = view.latest(&cut, key).unwrap();
                assert_eq!(v, expected.as_ref());
                checks.points += 1;
                if let Some(v) = v {
                    checks.hits += 1;
                    checks.inherited += usize::from(v.origin_id != cut.branch_id);
                    checks.deletes += usize::from(v.version.operation.is_deleted());
                }
            }
            let changed = feed
                .items
                .iter()
                .filter(|tx| tx.sequence <= seq)
                .flat_map(|tx| &tx.events)
                .any(|v| RANGE.contains(&v.version.entity.as_str()));
            assert_eq!(changed, seq > 0);
            assert_eq!(view.range_changed(&cut).unwrap(), changed);
            checks.ranges += 1;
            checks.invalidations += usize::from(changed);
        }
        for &id in &ids {
            let (expected, items) = if tip == &h.main {
                (
                    h.store.outcome(id).unwrap().map(|d| (d, None)),
                    &h.main_items,
                )
            } else {
                (
                    h.store
                        .branch_outcome("side", id)
                        .unwrap()
                        .map(|d| (d.outcome, Some(d.order))),
                    &h.side_items,
                )
            };
            let got = view.outcome(tip, id).unwrap();
            assert_eq!(got.map(|d| (d.outcome.clone(), d.order)), expected);
            checks.outcomes += 1;
            if let Some(d) = got {
                let item = items.iter().find(|i| i.id == id).unwrap();
                assert_eq!(d.intent, intent(tip, item.base, &item.request));
                let changed = history::changed_intent(item.request.clone());
                assert_ne!(d.intent, intent(tip, item.base, &changed));
                checks.conflicts += usize::from(d.outcome.status == TransactionStatus::Conflict);
                checks.read_only += usize::from(d.outcome.status == TransactionStatus::ReadOnly);
            } else {
                checks.misses += 1;
            }
        }
    }
    checks.baseline_contacts = view.contacts;
    assert_eq!(
        view.contacts,
        checks.points + checks.outcomes + COUNT * checks.ranges
    );
    assert_eq!(
        (
            checks.outcomes,
            checks.conflicts,
            checks.read_only,
            checks.misses
        ),
        (74, 6, 2, 22)
    );
    assert!(checks.hits > 0 && checks.inherited > 0 && checks.deletes > 0);
}

fn controls(h: &History, view: &mut View<'_>, checks: &mut Checks) {
    let first = BranchCut {
        sequence: 1,
        ..h.main.clone()
    };
    assert!(view.range_changed(&first).unwrap());
    assert!(!view.range_on(entity_owner(RANGE.start), &first).unwrap());
    checks.misrouted_misses += 1;
    let reused = h
        .side_items
        .iter()
        .map(|i| i.id.as_str())
        .find(|id| receipt_owner("main", id) != receipt_owner("side", id))
        .unwrap();
    assert!(view.outcome(&h.side, reused).unwrap().is_some());
    let wrong = view.read(receipt_owner("main", reused)).unwrap();
    assert!(!wrong.iter().flat_map(|(_,p)|p).any(|e|
        matches!(e,Effect::Outcome(d) if d.branch==h.side.branch_id && d.outcome.request_id==reused)));
    checks.misrouted_misses += 1;
}

fn withhold(
    h: &History,
    changes: &[Changes],
    expected: &[Prefix],
    step: usize,
    target: u16,
    c: &mut Checks,
) {
    let (mut router, mut owners) = Router::start(COUNT).unwrap();
    let mut queue = vec![];
    for (index, batch) in changes.iter().enumerate() {
        for post in router.publish(batch.clone()).unwrap() {
            let owner = &mut owners[usize::from(post.owner())];
            if post.owner() == target && index >= step {
                if index > step {
                    assert_eq!(owner.apply(&post).err().unwrap(), "missing earlier effect");
                    c.broken_links += 1;
                }
                queue.push(post);
            } else {
                assert!(router.confirm(&owner.apply(&post).unwrap()).unwrap());
            }
        }
    }
    let mut view = View::new(&router, &owners, h.main.store_id);
    for (i, prefix) in expected.iter().enumerate() {
        let got = view.read(i as u16);
        if i == usize::from(target) {
            assert!(got.is_err());
            c.missing_owner_refused += 1;
        } else {
            assert_eq!(got.unwrap(), prefix);
            c.unaffected += 1;
        }
    }
    for change in &changes[step].iter().find(|(o, _)| *o == target).unwrap().1 {
        match change {
            Effect::Outcome(d) => {
                let tip = if d.branch == h.main.branch_id {
                    &h.main
                } else {
                    &h.side
                };
                assert!(view.outcome(tip, &d.outcome.request_id).is_err());
            }
            Effect::Event(e) => {
                let tip = if e.origin_id == h.main.branch_id {
                    &h.main
                } else {
                    &h.side
                };
                assert!(view.latest(tip, &e.version.entity).is_err());
            }
        }
        c.incomplete_queries_refused += 1;
    }
    assert!(view.range_changed(&h.main).is_err());
    c.incomplete_ranges_refused += 1;
    let grant = router.grant();
    assert_eq!(grant.exceptions(), 1);
    let i = usize::from(target);
    let mut last = None;
    for post in queue {
        last = Some(owners[i].apply(&post).unwrap());
        c.recovery_posts += 1;
    }
    assert_eq!(
        owners[i].view(&grant, &router.fence()).unwrap(),
        expected[i]
    );
    c.complete_before_return += 1;
    assert!(router.confirm(&last.unwrap()).unwrap());
    assert_eq!(router.grant().exceptions(), 0);
    assert_eq!(
        owners[i].view(&router.grant(), &router.fence()).unwrap(),
        expected[i]
    );
    c.complete_after_return += 1;
}

#[test]
fn selective_delivery_matches_reopened_store() {
    let h = history::build();
    let changes = submissions(&h);
    let mut checks = Checks::default();
    let (mut r, mut owners): (Router, Vec<Owner<Payload>>) = Router::start(COUNT).unwrap();
    let mut expected = vec![Prefix::new(); COUNT];
    let mut posts = 0;
    let mut records = 0;
    for (i, batch) in changes.iter().enumerate() {
        for (owner, payload) in batch {
            expected[usize::from(*owner)].push((i as u64 + 1, payload.clone()));
            records += payload.len();
            posts += 1;
        }
        let old = r.grant();
        let fence = r.fence();
        let last = i + 1 == changes.len();
        let key = "rq/0036";
        if last {
            assert!(
                View::new(&r, &owners, h.main.store_id)
                    .outcome(&h.main, key)
                    .unwrap()
                    .is_none()
            );
        }
        for post in r.publish(batch.clone()).unwrap() {
            let ack = owners[usize::from(post.owner())].apply(&post).unwrap();
            assert!(r.confirm(&ack).unwrap());
        }
        if last {
            let o = &owners[usize::from(receipt_owner("main", key))];
            assert!(o.view(&old, &fence).is_err());
            assert!(o.view(&old, &r.fence()).is_err());
            assert!(o.view(&r.grant(), &fence).is_err());
            checks.stale_fences_refused += 3;
            let d = View::new(&r, &owners, h.main.store_id)
                .outcome(&h.main, key)
                .unwrap()
                .unwrap();
            assert_eq!(d.outcome.status, TransactionStatus::ReadOnly);
        }
    }
    assert_eq!((changes.len(), records), (52, 185));
    assert!(expected[..ACTIVE].iter().all(|p| !p.is_empty()) && expected[ACTIVE].is_empty());
    let mut view = View::new(&r, &owners, h.main.store_id);
    compare(&h, &mut view, &mut checks);
    controls(&h, &mut view, &mut checks);
    for (i, batch) in changes.iter().enumerate() {
        for &(target, _) in batch {
            withhold(&h, &changes, &expected, i, target, &mut checks);
        }
    }
    assert_eq!(checks.incomplete_queries_refused, records);
    assert_eq!(checks.missing_owner_refused, posts);
    assert_eq!(checks.complete_after_return, posts);
    println!(
        "\nQOREDB_DELIVERY_STORE {}",
        json!({
            "schema":"qoredb-reference/selective-delivery/v1","protocol_sha256":sha256_hex(PROTOCOL),
            "synthetic":true,"qualification_evidence":false,"promotion":false,
            "deployment_authorized":false,"hardware_timing":false,"checks":checks,
            "owners":COUNT,"idle":COUNT-ACTIVE,"decisions":changes.len(),"events":records-changes.len(),
            "selective_posts":posts,"full_deliveries":COUNT*changes.len()
        })
    );
}
