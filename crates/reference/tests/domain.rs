use qoredb::{
    RuleCompression,
    handoff::branches::{Action, Edit, Query, Request, Rule, Select, Write},
    quorum::{Answer, Command, Read},
};
use qoredb_reference::{catalog::Catalog, local::Local, stream::Subscription, view};
use std::{fs, sync::Arc};

fn commit(local: &mut Local, slot: u64, action: Action) {
    let base = view(local.service(), 0, 0, None).unwrap();
    let cmd = Command {
        actor: 0,
        request: Request {
            id: slot,
            base,
            action,
        },
    };
    let receipt = local.service_mut().commit(&cmd).unwrap();
    assert_eq!(receipt.sequence, slot);
}

fn change(slot: u64) -> Action {
    Action::Update(
        [0u8, 17]
            .map(|key| Write {
                key,
                time: if slot <= 2 { 20 } else { 10 },
                edit: Edit::Put(format!("red {key} at {slot}")),
            })
            .to_vec(),
    )
}

#[test]
fn old_cut_and_consumer_survive_a_split_and_projection_loss() {
    let tmp = tempfile::tempdir().unwrap();
    let mut local = Local::create(&tmp.path().join("authority"), [1, 2, 3]).unwrap();
    let root = tmp.path().join("serving");
    for n in 1..=3 {
        commit(&mut local, n, change(n));
    }
    let pin = view(local.service(), 0, 0, Some(2)).unwrap();
    let mut sub = Subscription::new(0, pin.clone());
    let mut catalog = Catalog::create(&root, local.service(), 0, 0, &RuleCompression).unwrap();
    let q = Query {
        select: Select::Latest,
        start: 0,
        end: 20,
        text: Some("red".into()),
    };
    let first = catalog.page(local.service(), 0, &pin, &q, None, 1).unwrap();
    let old = catalog.selection().clone();
    assert_eq!(first.hits[0].doc.key, 0);
    for n in 4..=12 {
        commit(&mut local, n, change(n));
    }
    catalog
        .refresh(local.service(), Arc::new(RuleCompression))
        .unwrap();
    assert!(catalog.staging());
    assert_eq!(catalog.selection().format, 1);
    commit(&mut local, 13, change(13));
    let now = view(local.service(), 0, 0, None).unwrap();
    assert!(
        catalog
            .point(local.service(), 0, &now, 0, Select::Latest)
            .is_err()
    );
    catalog
        .refresh(local.service(), Arc::new(RuleCompression))
        .unwrap();
    let last = catalog
        .page(local.service(), 0, &pin, &q, first.next, 1)
        .unwrap();
    assert!(last.next.is_none());
    assert_eq!(last.hits[0].doc.key, 17);
    assert_eq!(last.hits[0].doc.id.transaction, 2);
    let active = catalog.selection().clone();
    assert_eq!(active.format, 2);
    assert_ne!(active.generation, old.generation);
    drop(catalog);
    let dir = root.join(format!("g{}/projection/unit-even", active.generation));
    fs::rename(dir, root.join("lost")).unwrap();
    assert!(Catalog::open(&root, local.service(), &active).is_err());
    assert!(Catalog::recover(&root, local.service(), &old, &RuleCompression).is_err());
    let new = Catalog::recover(&root, local.service(), &active, &RuleCompression).unwrap();
    for v in [&pin, &now] {
        let answer = new
            .point(local.service(), 0, v, 17, Select::Effective(20))
            .unwrap();
        assert_eq!(answer.document.as_ref().unwrap().id.transaction, 2);
        assert_eq!(
            Answer::Point(answer),
            local
                .service()
                .read(0, Read::Point(v.clone(), 17, Select::Effective(20)))
                .unwrap()
        );
    }
    assert!(
        sub.consume(local.service(), 7, 1, |_| panic!("unexpected release"))
            .is_err()
    );
    let failed = sub.clone();
    assert!(
        sub.consume(local.service(), 0, 1, |_| Err("backpressure".into()))
            .is_err()
    );
    assert_eq!(sub, failed);
    let mut received = vec![];
    for target in [pin.clone(), now.clone()] {
        if sub.drained() {
            sub.follow(target).unwrap();
        }
        while !sub.drained() {
            sub.consume(local.service(), 0, 3, |values| {
                for d in values {
                    assert_eq!(d.changes.len(), 2);
                    received.push(d.position);
                }
                Ok(())
            })
            .unwrap();
        }
    }
    assert_eq!(received, (1..=13).collect::<Vec<_>>());
    commit(&mut local, 14, Action::Policy(Rule::Erase(17)));
    assert!(
        new.point(local.service(), 0, &pin, 17, Select::Latest)
            .is_err()
    );
    assert!(
        sub.follow(view(local.service(), 0, 0, None).unwrap())
            .is_err()
    );
    let current = new.selection().clone();
    let regranted = view(local.service(), 0, 0, Some(2)).unwrap();
    drop(new);
    let rebuilt = Catalog::recover(&root, local.service(), &current, &RuleCompression).unwrap();
    let erased = rebuilt
        .point(local.service(), 0, &regranted, 17, Select::Latest)
        .unwrap();
    assert_eq!(erased.document.unwrap().edit, Edit::Erased);
}
