use super::cluster::Wire;
use super::{Arm, CAP, EPOCH, LIMIT, at, bytes, us};
use qoredb::quorum::live::{Learner, Reservation, Window};
use qoredb::quorum::{Config, Failure, Head, Snapshot};
use serde::Serialize;
use std::path::Path;
use std::time::Instant;

#[derive(Serialize, Debug, PartialEq)]
pub(super) enum Activity {
    Quiet,
    Idle,
    Suspended,
    Expired,
    TermChange,
    Installed,
}

#[derive(Serialize)]
pub(super) struct Grant {
    pub start: u64,
    pub end: u64,
    pub head: Head,
    pub action: Activity,
    pub window: Option<Window>,
    pub sizes: Vec<usize>,
    pub window_bytes: u64,
    pub blocks: u64,
    pub ledger: u64,
    pub bodies: u64,
    pub projection: u64,
}

impl Grant {
    fn new(t: &Snapshot, start: u64) -> Self {
        Self {
            start,
            end: start,
            head: t.head.clone(),
            action: Activity::Quiet,
            window: None,
            sizes: Vec::new(),
            window_bytes: 0,
            blocks: 0,
            ledger: t.ledger,
            bodies: t.bodies,
            projection: t.projection,
        }
    }
}

pub(super) struct Repair {
    pub initial: Snapshot,
    pub setup: Vec<Grant>,
    pub ticks: Vec<Grant>,
    pub resumed: Snapshot,
    pub target: Learner,
}

pub(super) fn seed(link: &Wire, root: &Path, cfg: Config, start: Instant) -> Repair {
    let mut target = Learner::open(root, cfg).unwrap();
    let initial = target.snapshot().unwrap();
    let mut setup = Vec::new();
    for i in 0..2 {
        let mut grant = Grant::new(&target.snapshot().unwrap(), us(start));
        install(
            &mut grant,
            link,
            &mut target,
            &mut CAP.reserve(i).unwrap(),
            8,
        );
        grant.end = us(start);
        assert_eq!(grant.sizes.len(), 4);
        setup.push(grant);
    }
    let resumed = target.snapshot().unwrap();
    assert_eq!(resumed.head.slot, 8);
    Repair {
        initial,
        setup,
        ticks: Vec::new(),
        resumed,
        target,
    }
}

fn install(g: &mut Grant, link: &Wire, t: &mut Learner, budget: &mut Reservation, ceiling: u64) {
    let base = t.base().unwrap();
    let from = base.head.slot;
    let pinned = {
        let (a, b) = (link.member(1), link.member(2));
        Window::prefix(
            [a.as_ref().unwrap(), b.as_ref().unwrap()],
            base,
            0,
            CAP,
            ceiling,
        )
    };
    let window = match pinned {
        Err(Failure::NoQuorum) => {
            g.action = Activity::TermChange;
            return;
        }
        Ok(None) => {
            g.action = Activity::Idle;
            return;
        }
        Ok(Some(w)) => w,
        Err(e) => panic!("unexpected pin refusal: {e:?}"),
    };
    t.begin(&window).unwrap();
    let pieces: Vec<_> = (from + 1..=window.through().slot)
        .map(|slot| {
            link.member(1)
                .as_mut()
                .unwrap()
                .export(&window, slot, false)
                .unwrap()
        })
        .collect();
    g.sizes = pieces.iter().map(|p| p.bytes().unwrap()).collect();
    let tip = budget.install(t, &pieces).unwrap();
    assert_eq!(tip, *window.through());
    let snap = t.snapshot().unwrap();
    assert_eq!(tip, snap.head);
    assert_eq!((snap.member, snap.term, snap.work.votes), (3, 0, 0));
    g.action = Activity::Installed;
    g.head = tip;
    g.ledger = snap.ledger;
    g.projection = snap.projection;
    g.bodies = snap.bodies;
    g.blocks = t.take_index_work().blocks;
    g.window_bytes = bytes(&window);
    g.window = Some(window);
}

impl Repair {
    pub fn run(mut self, link: Wire, root: &Path, cfg: Config, arm: Arm, clock: Instant) -> Self {
        let mut budget = CAP.reserve(0).unwrap();
        let mut cursor = self.resumed.clone();
        let mut target = Some(self.target);
        for epoch in 0..32 {
            if epoch > 0 {
                budget.advance(epoch).unwrap();
            }
            let due = epoch * EPOCH + if epoch == 8 { 0 } else { 100_000 };
            at(clock, due);
            let mut g = Grant::new(&cursor, us(clock));
            if epoch == 8 {
                drop(target.take().unwrap());
            }
            if epoch == 11 {
                let t = Learner::open(root, cfg).unwrap();
                self.resumed = t.snapshot().unwrap();
                assert_eq!(self.resumed.head, cursor.head);
                assert_eq!(self.resumed.work.replayed, 0);
                target = Some(t);
            }
            if let Some(t) = &mut target {
                let periodic = epoch < 8 && arm != Arm::Follow;
                if us(clock) >= (epoch + 1) * EPOCH {
                    g.action = Activity::Expired;
                } else if !periodic || epoch >= 3 {
                    let ceiling = if periodic { 16 } else { u64::MAX };
                    install(&mut g, &link, t, &mut budget, ceiling);
                    cursor = t.snapshot().unwrap();
                }
            } else {
                g.action = Activity::Suspended;
            }
            g.end = us(clock);
            self.ticks.push(g);
        }
        self.target = target.unwrap();
        self
    }

    pub fn drain(&mut self, link: &Wire, clock: Instant) -> Vec<Grant> {
        let mut grants = vec![];
        let mut earliest = LIMIT;
        for i in 0..16 {
            let snapshot = self.target.snapshot().unwrap();
            if snapshot.head.slot == 72 {
                break;
            }
            at(clock, earliest);
            let mut g = Grant::new(&snapshot, us(clock));
            earliest = g.start + EPOCH;
            install(
                &mut g,
                link,
                &mut self.target,
                &mut CAP.reserve(32 + i).unwrap(),
                72,
            );
            g.end = us(clock);
            assert_eq!(g.action, Activity::Installed);
            grants.push(g);
        }
        assert_eq!(self.target.snapshot().unwrap().head.slot, 72);
        grants
    }
}
