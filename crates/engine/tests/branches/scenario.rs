use qoredb::VersionId;
use qoredb::handoff::Boundary;
use serde::Serialize;

use super::*;

#[derive(Serialize, Default)]
struct Checks {
    views: u64,
    points: u64,
    pages: u64,
    hits: u64,
    feed_pages: u64,
    events: u64,
    empty_continuations: u64,
}

fn submit(c: &Client, model: &mut Oracle, base: &View, id: u64, action: Action) -> u64 {
    let req = Request {
        id,
        base: base.clone(),
        action,
    };
    let receipt = c.commit(&req);
    let count = match &req.action {
        Action::Update(w) => w.len(),
        _ => 0,
    };
    assert_eq!(receipt.events as usize, count);
    model.accept(receipt.sequence, &req);
    receipt.sequence
}

fn verify(c: &Client, model: &Oracle, v: &View, checks: &mut Checks) {
    checks.views += 1;
    let selects = [
        Select::Latest,
        Select::All,
        Select::Oldest,
        Select::Effective(5),
        Select::Effective(40),
        Select::Exact(VersionId {
            transaction: 1,
            ordinal: 1,
        }),
    ];
    for select in selects {
        for text in [None, Some("red"), Some("BLUE RED red")] {
            let q = Query {
                select,
                start: 0,
                end: 255,
                text: text.map(str::to_string),
            };
            let want = model.page(v, &q);
            let mut hits = vec![];
            let mut cursor = None;
            loop {
                let page = c.page(v, &q, cursor, 1);
                checks.pages += 1;
                hits.extend(page.items);
                assert!(hits.len() <= want.len());
                if page.next.is_none() {
                    break;
                }
                assert!(hits.len() < want.len());
                cursor = page.next;
            }
            assert_eq!(hits, want, "{v:?} {q:?}");
            checks.hits += hits.len() as u64;
        }
        if select != Select::All {
            for key in [1, 2, 130, 131, 140] {
                let Reply::Point(result) = c.ok(Call::Point(v.branch, v.clone(), key, select))
                else {
                    panic!()
                };
                assert_eq!(
                    result,
                    Point {
                        view: v.clone(),
                        key,
                        select,
                        document: model.point(v, key, select)
                    }
                );
                checks.points += 1;
            }
        }
    }
    let mut cursor = None;
    let mut got = vec![];
    for _ in 0..v.cut.through {
        let Reply::Feed(page) = c.ok(Call::Feed(v.branch, v.clone(), cursor.take(), 1)) else {
            panic!()
        };
        assert_eq!(page.view, *v);
        assert_eq!(page.query, None);
        assert!(page.items.len() <= 1);
        checks.feed_pages += 1;
        if page.items.is_empty() && page.next.is_some() {
            checks.empty_continuations += 1
        }
        got.extend(page.items);
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    assert!(cursor.is_none());
    assert_eq!(got, model.feed(v));
    checks.events += got.len() as u64;
}

fn scores(c: &Client, v: &View) -> Vec<(u8, u64, u64)> {
    c.page(v, &red(), None, 10)
        .items
        .into_iter()
        .map(|h| {
            let score = h.score.unwrap();
            (h.doc.key, score.numerator, score.denominator)
        })
        .collect()
}

pub(super) fn exercise(plan: Plan) {
    let mut cluster = Cluster::new(plan);
    let c = cluster.client.clone();
    let mut model = Oracle::new();
    let mut checks = Checks::default();
    let update = Action::Update;
    submit(
        &c,
        &mut model,
        &c.view(0),
        1,
        update(vec![doc(1, 30, "red"), doc(2, 30, "red red ash ash")]),
    );
    let base = c.view(0);
    let original = scores(&c, &base);
    assert_eq!(original, [(1, 20, 31), (2, 40, 69)]);
    submit(
        &c,
        &mut model,
        &base,
        2,
        update(vec![doc(1, 40, "blue"), doc(130, 31, "parent")]),
    );
    for b in [1, 2] {
        submit(
            &c,
            &mut model,
            &base,
            2 + u64::from(b),
            Action::Fork { child: b, owner: b },
        );
        assert_eq!(scores(&c, &c.view(b)), original);
    }
    let old = c.view(1);
    let nonmatch = ["gray"; 14].join(" ");
    let req = Request {
        id: 5,
        base: old.clone(),
        action: update(vec![doc(140, 50, &nonmatch)]),
    };
    let lost = cluster.restart(Some((Boundary::Closed, Call::Commit(1, req.clone()))), 0);
    assert_eq!(c.view(1).cut.through, 5);
    let receipt = c.commit(&req);
    assert_eq!((receipt.sequence, receipt.events), (5, 1));
    model.accept(receipt.sequence, &req);
    assert_eq!(c.commit(&req), receipt);
    let wrong = Request {
        action: update(vec![doc(140, 50, "changed")]),
        ..req.clone()
    };
    assert_eq!(
        c.run(Call::Commit(1, wrong)).result.unwrap_err(),
        Error::Mismatch
    );
    let reversed = c.view(1);
    let rank = scores(&c, &reversed);
    assert_eq!(rank, [(2, 152, 207), (1, 76, 104)]);
    assert_eq!(scores(&c, &c.view(2)), original);
    let old_page = c.page(&reversed, &red(), None, 1);
    let Reply::Feed(first) = c.ok(Call::Feed(1, reversed.clone(), None, 1)) else {
        panic!()
    };
    let mut subscriber = first.items;
    let mut cursor = first.next;
    verify(&c, &model, &reversed, &mut checks);

    c.ok(Call::Start);
    let a = Request {
        id: 6,
        base: c.view(1),
        action: update(vec![doc(2, 5, "blue")]),
    };
    let b = Request {
        id: 7,
        base: c.view(2),
        action: update(vec![
            Write {
                key: 1,
                time: 10,
                edit: Edit::Delete("private".into()),
            },
            doc(131, 35, "red blue"),
        ]),
    };
    let barrier = std::sync::Barrier::new(2);
    let run = |request: &Request| {
        barrier.wait();
        c.commit(request).sequence
    };
    let mut races = std::thread::scope(|scope| {
        let r = scope.spawn(|| run(&a));
        let right = run(&b);
        [(r.join().unwrap(), &a), (right, &b)]
    });
    races.sort_by_key(|(n, _)| *n);
    for (n, r) in races {
        model.accept(n, r)
    }
    let stale = Request {
        id: 8,
        base: a.base.clone(),
        action: update(vec![doc(2, 5, "wrong")]),
    };
    assert_eq!(
        c.run(Call::Commit(1, stale)).result.unwrap_err(),
        Error::Conflict
    );
    submit(
        &c,
        &mut model,
        &c.view(1),
        8,
        update(vec![doc(2, 5, "RED amber")]),
    );
    let tombstone = c.view(2);
    let handoff = cluster.restart(Some((Boundary::Fenced, Call::Finish)), 0);
    assert_eq!(c.view(1).cut.epoch, 2);
    assert_eq!(c.commit(&req), receipt);
    assert_eq!(
        c.page(&reversed, &red(), old_page.next, 1).items,
        model.page(&reversed, &red())[1..]
    );
    while let Some(next) = cursor {
        let Reply::Feed(page) = c.ok(Call::Feed(1, reversed.clone(), Some(next), 1)) else {
            panic!()
        };
        subscriber.extend(page.items);
        cursor = page.next;
    }
    assert_eq!(subscriber, model.feed(&reversed));
    let live = c.view(1);
    let Reply::Feed(delta) = c.ok(Call::Follow(1, reversed.clone(), live.clone(), 8)) else {
        panic!()
    };
    assert!(delta.next.is_none());
    subscriber.extend(delta.items);
    assert_eq!(subscriber, model.feed(&live));
    for view in [&old, &base, &tombstone, &c.view(0), &c.view(1)] {
        verify(&c, &model, view, &mut checks);
    }
    submit(
        &c,
        &mut model,
        &c.view(2),
        9,
        update(vec![Write {
            key: 1,
            time: 31,
            edit: Edit::Restore("red blue".into()),
        }]),
    );
    assert_eq!(
        c.run(Call::View(1, 2, None)).result.unwrap_err(),
        Error::Forbidden
    );
    let before = c.view(1);
    c.ok(Call::Invalidate(1));
    let gap_restart = cluster.restart(None, 0);
    let gap = c.view(1);
    assert_eq!(
        c.run(Call::Page(1, gap.clone(), red(), None, 1))
            .result
            .unwrap_err(),
        Error::Gap
    );
    assert_eq!(
        c.run(Call::Point(1, gap, 1, Select::Latest))
            .result
            .unwrap_err(),
        Error::Gap
    );
    verify(&c, &model, &c.view(2), &mut checks);
    let repair = c.run(Call::Rebuild(1));
    assert!(repair.result.is_ok());
    assert_eq!(repair.index.rebuild_groups, 2);
    let after = c.view(1);
    assert_eq!(before.cut.through, after.cut.through);
    assert_eq!(scores(&c, &before), scores(&c, &after));
    verify(&c, &model, &after, &mut checks);
    submit(
        &c,
        &mut model,
        &c.view(0),
        10,
        Action::Policy(Rule::Deny(1, true)),
    );
    assert_eq!(
        c.run(Call::Page(1, old.clone(), red(), None, 1))
            .result
            .unwrap_err(),
        Error::Stale
    );
    verify(
        &c,
        &model,
        &c.at(1, Some(reversed.cut.clone())),
        &mut checks,
    );
    submit(
        &c,
        &mut model,
        &c.view(0),
        11,
        Action::Policy(Rule::Block(2, true)),
    );
    assert_eq!(
        c.run(Call::View(2, 2, None)).result.unwrap_err(),
        Error::Forbidden
    );
    submit(
        &c,
        &mut model,
        &c.view(0),
        12,
        Action::Policy(Rule::Erase(2)),
    );
    submit(
        &c,
        &mut model,
        &c.view(0),
        13,
        Action::Policy(Rule::Deny(1, false)),
    );
    let policy_restart = cluster.restart(None, 13);
    assert_eq!(
        c.run(Call::View(2, 2, None)).result.unwrap_err(),
        Error::Forbidden
    );
    submit(
        &c,
        &mut model,
        &c.view(0),
        14,
        Action::Policy(Rule::Block(2, false)),
    );
    let erased = Request {
        id: 15,
        base: c.view(2),
        action: update(vec![doc(2, 80, "resurrection")]),
    };
    assert_eq!(
        c.run(Call::Commit(2, erased)).result.unwrap_err(),
        Error::Erased
    );
    for view in [
        c.view(0),
        c.view(1),
        c.view(2),
        c.at(1, Some(reversed.cut)),
        c.at(2, Some(tombstone.cut)),
    ] {
        verify(&c, &model, &view, &mut checks);
    }
    assert_eq!(model.through(), 14);
    assert_eq!(c.view(0).cut.through, 14);
    println!(
        "branch-history {}",
        serde_json::json!({
            "plan":plan, "checks":checks,"original":original,"reversed":rank,
            "order":races.map(|(_,r)|r.id), "through":model.through(),
            "recovery":[lost,handoff,gap_restart,policy_restart],
            "rebuild":repair.index, "rebuild_service_us":repair.service_us,
        })
    );
}
