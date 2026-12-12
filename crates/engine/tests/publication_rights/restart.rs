use serde::Serialize;

use super::NEW;
use super::journal::{Error, Journal, Kind, Receipt, Request, Rows, View};
use super::protocol::{Design, Reachable, Work, old_publish};

#[derive(Serialize)]
pub struct Restart {
    durable: usize,
    delivered: usize,
    reopen: Work,
    retry: Work,
}

#[derive(Serialize)]
pub struct Outcome {
    feed: Vec<u8>,
    receipts: Vec<Receipt>,
    witness: Journal,
    restarts: Vec<Restart>,
}

struct Fork {
    cut: usize,
    private: Journal,
}

impl Fork {
    fn read(&self, main: &View) -> Rows {
        let mut rows = main.pin(self.cut).unwrap();
        for (i, req) in self.private.reopen().unwrap().feed.into_iter().enumerate() {
            rows.apply(req, self.cut + i + 1).unwrap();
        }
        rows
    }
}

fn check(view: &View, old: Option<Request>, durable: usize) {
    let mut expected: Vec<_> = old.into_iter().collect();
    expected.extend_from_slice(&NEW[..durable]);
    assert_eq!(view.feed, expected);
    assert_eq!(view.epoch, if durable == 0 { 1 } else { 2 });
    let mut rows = Rows::base();
    assert_eq!(view.pin(0).unwrap(), rows);
    if let Some(req) = old {
        match req.id {
            1 => rows.range = [Some(10), None],
            2 => rows.range = [None, Some(11)],
            _ => unreachable!(),
        }
        if req.kind == Kind::Joint {
            rows.secondary = Some(req.value);
        }
        assert_eq!(view.pin(1).unwrap(), rows);
    }
    let base = usize::from(old.is_some());
    if durable >= 1 {
        rows.fresh = Some(42);
        assert_eq!(view.pin(base + 1).unwrap(), rows);
    }
    if durable == 2 {
        rows.retired = None;
        rows.deleted_at = Some(base + 2);
    }
    assert_eq!(view.rows, rows);
    assert_eq!(view.pin(expected.len()).unwrap(), rows);
    assert_eq!(view.pin(expected.len() + 1), Err(Error::Unavailable));
}

fn challenge(
    mut nodes: Reachable,
    design: Design,
    old: Option<Request>,
    pending: Request,
    fork: &Fork,
) {
    let mut work = Work::default();
    let before = nodes.clone();
    let restore = Request::new(8, Kind::Restore, 77);
    let stale = old_publish(
        design,
        &mut Journal::default(),
        &mut nodes,
        restore,
        &mut work,
    );
    assert_eq!(stale, Err(Error::Stale));
    if let Some(req) = old {
        let expected = Receipt {
            id: req.id,
            position: 1,
        };
        assert_eq!(
            nodes.publish(design, &[req], &mut work).unwrap(),
            [expected]
        );
        let changed = Request { value: 99, ..req };
        assert_eq!(
            nodes.publish(design, &[changed], &mut work),
            Err(Error::Conflict)
        );
    }
    assert_eq!(nodes, before);
    assert!(work.appends.is_empty());

    // The second claimant relied on the same (now potentially stale) empty range.
    let result = nodes.publish(design, &[pending], &mut work);
    if old.is_some() {
        assert_eq!(result, Err(Error::Predicate));
        assert_eq!(nodes, before);
    } else {
        assert_eq!(result.unwrap()[0].position, 3);
    }
    let view = nodes.recover(design, &mut work).unwrap();
    assert_eq!(view.rows.retired, None);
    assert_eq!(view.rows.deleted_at, Some(2 + usize::from(old.is_some())));
    assert_eq!(view.rows.fresh, Some(42));
    assert_eq!(view.pin(0).unwrap(), Rows::base());
    let branch = fork.read(&view);
    assert_eq!(branch.retired, Some(99));
    assert_eq!(branch.fresh, Some(17));
    assert_eq!(branch.range, [None; 2]);
    assert_eq!(branch.secondary, None);
}

fn restart(
    design: Design,
    snapshot: &Reachable,
    old: Option<Request>,
    pending: Request,
    durable: usize,
    delivered: &[Receipt],
    fork: &Fork,
) -> Restart {
    let mut reopen = Work::default();
    let mut nodes = snapshot.clone();
    let prior = nodes.recover(design, &mut reopen).unwrap();
    check(&prior, old, durable);
    let pinned = fork.read(&prior);
    let mut retry = Work::default();
    let mut recovered = vec![];
    for group in NEW.chunks(design.width()) {
        recovered.extend(nodes.publish(design, group, &mut retry).unwrap());
    }
    assert!(recovered.starts_with(delivered));
    assert_eq!(retry.appends.len(), (NEW.len() - durable) / design.width());
    for (i, receipt) in recovered.iter().enumerate() {
        assert_eq!(receipt.id, NEW[i].id);
        assert_eq!(receipt.position, usize::from(old.is_some()) + i + 1);
    }
    let current = nodes.recover(design, &mut Work::default()).unwrap();
    check(&current, old, NEW.len());
    assert!(current.feed.starts_with(&prior.feed));
    assert_eq!(fork.read(&current), pinned);
    challenge(nodes, design, old, pending, fork);
    Restart {
        durable,
        delivered: delivered.len(),
        reopen,
        retry,
    }
}

pub fn exercise(
    design: Design,
    initial: &Reachable,
    old: Option<Request>,
    pending: Request,
    work: &mut Work,
) -> Option<Outcome> {
    let mut fork = Fork {
        cut: 0,
        private: Journal::default(),
    };
    fork.private
        .append(1, &[Request::new(7, Kind::Put, 17)])
        .unwrap();
    let mut states = vec![(initial.clone(), 0)];
    let mut nodes = initial.clone();
    let mut receipts = vec![];
    for group in NEW.chunks(design.width()) {
        match nodes.publish(design, group, work) {
            Ok(acked) => receipts.extend(acked),
            Err(Error::Unavailable) => {
                assert_eq!(design, Design::Private);
                assert_eq!(&nodes, initial);
                assert!(work.appends.is_empty());
                return None;
            }
            Err(err) => panic!("unexpected publication failure {err:?}"),
        }
        states.push((nodes.clone(), receipts.len()));
    }
    assert_ne!(design, Design::Private);
    let view = nodes.recover(design, &mut Work::default()).unwrap();
    check(&view, old, NEW.len());
    let mut restarts = vec![];
    for (snapshot, durable) in states {
        for delivered in 0..=durable {
            restarts.push(restart(
                design,
                &snapshot,
                old,
                pending,
                durable,
                &receipts[..delivered],
                &fork,
            ));
        }
    }
    Some(Outcome {
        feed: view.feed.iter().map(|r| r.id).collect(),
        receipts,
        witness: nodes.w.unwrap(),
        restarts,
    })
}
