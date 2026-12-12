//! Finite, logical work model for docs/research/renewal-protocol.md.

#[path = "renewal/controls.rs"]
mod controls;
#[path = "renewal/guards.rs"]
mod guards;
#[path = "renewal/history.rs"]
mod history;
#[path = "renewal/movement.rs"]
mod movement;
#[path = "renewal/roots.rs"]
mod roots;

use guards::Generation::{Original, Replacement};
use guards::{Scheme, Ticket, Work};
use history::Fact::{Deleted, Live, Never, NotRetained};
use history::{Backup, Catalog, Fact, LATE, Policy, ReadView};
use movement::{MoveWork, Slot};
use roots::{Cut, Roots};

#[derive(Debug, PartialEq, Eq)]
enum Error {
    Coverage,
    Policy,
    Conflict,
    Guard,
    Stale,
    Busy,
}

type Result<T> = std::result::Result<T, Error>;

const SCHEMES: [Scheme; 2] = [Scheme::Reverse, Scheme::Frontier];
const ORDERS: [[usize; 3]; 6] = [
    [1, 2, 3],
    [1, 3, 2],
    [2, 1, 3],
    [2, 3, 1],
    [3, 1, 2],
    [3, 2, 1],
];

fn register(extra: usize) -> Roots {
    let mut roots = Roots::new();
    roots.pin(0, 0);
    roots.branch(1, 0);
    roots.pin(1, 1);
    roots.subscribe(1);
    for child in 2..extra + 2 {
        roots.branch(child, 1);
        roots.pin(child, child);
    }
    assert!(!roots.drop_branch(1));
    roots
}

fn release(roots: &mut Roots, extra: usize) {
    for child in 2..extra + 2 {
        roots.release(child);
        assert!(roots.drop_branch(child));
    }
    roots.unsubscribe();
    roots.release(1);
    assert!(roots.drop_branch(1));
    roots.release(0);
    assert!(roots.drained());
}

fn assert_views(view: &ReadView<'_>, roots: &Roots, erased: bool) {
    let pinned = roots.cut(0);
    let fork = roots.cut(1);
    let head = Cut::Main(3);
    assert_eq!(view.point(pinned, 'A', None), Live((2, 0), 2));
    assert_eq!(view.point(pinned, 'A', Some(25)), Live((1, 0), 1));
    assert_eq!(view.point(head, 'A', None), Live((3, 0), 6));
    assert_eq!(view.point(head, 'A', Some(25)), Live((3, 0), 6));
    assert_eq!(view.point(head, 'A', Some(35)), Live((2, 0), 2));
    assert_eq!(
        view.point(fork, 'A', None),
        Deleted {
            id: (4, 0),
            predecessor: (2, 0)
        }
    );
    assert_eq!(view.point(fork, 'A', Some(34)), Live((2, 0), 2));
    assert_eq!(view.point(fork, 'C', None), Live((2, 2), 5));
    assert_eq!(view.point(head, 'C', None), Live((3, 1), 7));
    assert_eq!(view.point(head, 'D', None), Never);
    assert_eq!(view.exact((1, 1)), Live((1, 1), 4));
    let selected = if erased {
        NotRetained((2, 1))
    } else {
        Live((2, 1), 3)
    };
    for cut in [head, pinned, fork] {
        assert_eq!(view.point(cut, 'B', None), selected);
    }
    assert_eq!(view.exact((2, 1)), selected);
    assert_eq!(view.feed(1), suffix(selected));
}

fn suffix(b: Fact) -> Vec<(u8, Vec<Fact>)> {
    vec![
        (2, vec![Live((2, 0), 2), b, Live((2, 2), 5)]),
        (3, vec![Live((3, 0), 6), Live((3, 1), 7)]),
    ]
}

fn check_live(slot: &Slot, catalog: &Catalog, policy: &Policy, roots: &Roots) {
    let view = catalog
        .open(slot.locate().unwrap(), *policy, Some(policy))
        .unwrap();
    assert_views(&view, roots, *policy != Policy::initial());
}

fn observed(view: &ReadView<'_>, roots: &Roots) -> serde_json::Value {
    let head = Cut::Main(3);
    let as_of = [25, 35].map(|at| view.point(head, 'A', Some(at)));
    serde_json::json!({
        "pinned": view.point(roots.cut(0), 'A', None),
        "fork": view.point(roots.cut(1), 'A', None),
        "latest": view.point(head, 'A', None),
        "as_of": as_of,
        "redaction": view.point(head, 'B', None),
        "prior": view.exact((1, 1)),
        "feed": view.feed(roots.cursor()),
    })
}

fn check_backup(backup: &mut Backup, roots: &Roots, policy: &Policy) -> serde_json::Value {
    assert_eq!(
        backup.restore(backup.old_policy, None).unwrap_err(),
        Error::Policy
    );
    assert_eq!(
        backup.restore(backup.old_policy, Some(policy)).unwrap_err(),
        Error::Policy
    );
    assert_eq!(
        backup.restore(policy.foreign(), Some(policy)).unwrap_err(),
        Error::Policy
    );
    let restored = backup.restore(*policy, Some(policy)).unwrap();
    assert_views(&restored, roots, true);
    backup.catalog.retry_all();
    observed(&restored, roots)
}

fn schedule(scheme: Scheme, extra: usize, order: [usize; 3], early: bool, crash: usize) {
    let mut slot = Slot::new(scheme);
    let mut work = Work::default();
    let mut movement = MoveWork::default();
    let mut policy = Policy::initial();
    let mut catalog = Catalog::base();
    let old = [(); 3].map(|()| slot.borrow(Original, &mut work).unwrap());
    let view = catalog
        .open(slot.held(old[0]).unwrap(), policy, Some(&policy))
        .unwrap();
    catalog.delete_on_fork(&view);
    let mut roots = register(extra);
    let registered = roots.writes;
    if crash == 0 {
        slot.restart();
    }
    let mut pending = Some(slot.stage(&mut movement).unwrap());
    if crash == 1 {
        pending = None;
        slot.restart();
    }
    if slot.replacement.is_none() {
        let copy = pending.unwrap_or_else(|| slot.stage(&mut movement).unwrap());
        slot.seal(copy, &mut movement).unwrap();
    }
    assert_eq!(catalog.commit(13, &LATE), Ok(3));
    let mut backup = Backup {
        original: slot.locate().unwrap().clone(),
        manifest: slot.expected,
        catalog: catalog.clone(),
        old_policy: policy,
    };
    assert_views(
        &backup.restore(policy, Some(&policy)).unwrap(),
        &roots,
        false,
    );
    if early {
        policy.erase();
    }
    if crash == 2 {
        slot.restart();
    }
    check_live(&slot, &catalog, &policy, &roots);
    assert_eq!(slot.retire(&mut movement), Err(Error::Stale));
    slot.switch(&mut movement).unwrap();
    if crash == 3 {
        slot.restart();
    }
    assert_eq!(slot.switch(&mut movement), Err(Error::Stale));
    assert_eq!(slot.borrow(Original, &mut work), Err(Error::Stale));
    let fresh = slot.borrow(Replacement, &mut work).unwrap();
    assert_eq!(old[0].1, fresh.1);
    for (i, n) in order.into_iter().enumerate() {
        let ticket = old[n - 1];
        assert_eq!(slot.retire(&mut movement), Err(Error::Busy));
        let held = slot.held(ticket).unwrap();
        let view = catalog.open(held, policy, Some(&policy)).unwrap();
        assert_views(&view, &roots, early);
        assert_eq!(slot.release(ticket, &mut work), Ok(true));
        if crash == i + 4 {
            slot.restart();
        }
        assert_eq!(slot.release(ticket, &mut work), Ok(false));
        assert!(matches!(slot.held(ticket), Err(Error::Guard)));
        assert!(slot.held(fresh).is_ok());
    }
    assert_eq!(slot.retire(&mut movement), Ok(true));
    if crash == 7 {
        slot.restart();
    }
    assert_eq!(slot.retire(&mut movement), Ok(false));
    assert!(slot.original.is_none());
    assert_eq!(roots.writes, registered);
    check_live(&slot, &catalog, &policy, &roots);
    if !early {
        policy.erase();
    }
    let active = slot.held(fresh).unwrap();
    let view = catalog.open(active, policy, Some(&policy)).unwrap();
    assert_views(&view, &roots, true);
    let replacement = observed(&view, &roots);
    assert_eq!(slot.release(fresh, &mut work), Ok(true));
    assert_eq!(slot.release(fresh, &mut work), Ok(false));
    assert!(slot.drained());
    catalog.retry_all();
    let restored = check_backup(&mut backup, &roots, &policy);
    assert_eq!(replacement, restored);

    slot.replacement = None;
    slot.restart();
    let fallback = catalog
        .open(slot.locate().unwrap(), policy, Some(&policy))
        .unwrap();
    assert_views(&fallback, &roots, true);
    let recovered = observed(&fallback, &roots);
    assert_eq!(recovered, restored);
    // This is a post-move oracle walk, not part of the retirement path.
    for child in 2..extra + 2 {
        assert_eq!(
            fallback.point(roots.cut(child), 'B', None),
            NotRetained((2, 1))
        );
        assert_eq!(
            fallback.point(roots.cut(child), 'A', None),
            Deleted {
                id: (4, 0),
                predecessor: (2, 0)
            }
        );
    }
    for (position, members) in suffix(NotRetained((2, 1))) {
        let page = fallback.feed(roots.cursor());
        assert_eq!(page[0], (position, members));
        roots.acknowledge(position);
    }
    assert!(fallback.feed(roots.cursor()).is_empty());
    catalog.retry_all();
    release(&mut roots, extra);
    let unpinned = catalog
        .open(slot.locate().unwrap(), policy, Some(&policy))
        .unwrap();
    assert_eq!(unpinned.exact((1, 0)), Live((1, 0), 1));
    assert_eq!(unpinned.feed(1), suffix(NotRetained((2, 1))));
    slot.fallback = None;
    assert!(matches!(slot.locate(), Err(Error::Coverage)));
    println!(
        "renewal-case {}",
        serde_json::json!({
            "index":scheme,"extra":extra,"order":order,"early":early,"crash":crash,
            "registered":registered,"root_writes":roots.writes,"guards":work,"movement":movement,
            "observed":recovered,
        })
    );
}

#[test]
fn interrupted_renewal() {
    for scheme in SCHEMES {
        for extra in [0, 16, 256] {
            for order in ORDERS {
                for early in [false, true] {
                    for crash in 0..8 {
                        schedule(scheme, extra, order, early, crash);
                    }
                }
            }
        }
    }
}
