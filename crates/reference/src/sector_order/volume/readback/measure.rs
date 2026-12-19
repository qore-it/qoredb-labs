use super::*;
use order::sector::volume::pair::Cut;
use qoredb::quorum::Failure;
use std::{sync::mpsc, thread, time::Duration};
use volume::fence::overlap::{
    Bill,
    retire::{Subsets, Work},
};

const WAIT: Duration = Duration::from_secs(30);

enum Plan<'a> {
    Both(Work<'a>),
    Separate(Subsets<'a>, ReadLease),
}

enum Due {
    Joint(Ticket),
    Single(Ticket<1>),
}

impl Plan<'_> {
    fn prepare(
        &self,
        i: usize,
        hook: impl FnMut(Edge) -> bool,
    ) -> std::result::Result<Bill, Failure> {
        match self {
            Self::Both(w) => w.prepare(i, hook),
            Self::Separate(w, lease) => w.prepare(i, *lease, hook),
        }
    }

    fn publish(
        &self,
        mask: u8,
        hook: impl FnMut(Edge) -> bool,
        serve: impl FnOnce(&Grant),
    ) -> Result<(Grant, Due)> {
        match self {
            Self::Both(w) => checked(w.publish(hook, serve)).map(|(g, t)| (g, Due::Joint(t))),
            Self::Separate(w, _) => checked(w.select(mask.trailing_zeros() as usize, hook, serve))
                .map(|(g, t)| (g, Due::Single(t))),
        }
    }
}

pub(super) struct Run<'a> {
    pub dir: &'a Path,
    pub s: &'a Station,
    pub meter: &'a Meter,
    pub kind: ArmKind,
    pub targets: Targets,
    pub start: Instant,
}

impl Run<'_> {
    fn pay<const N: usize>(&self, t: &Ticket<N>) -> Result<wire::Payment> {
        let charge = t.charge();
        let cleanup = retire::measure::reclaim(self.s, t, self.start)?;
        let replay = refusal(self.s.reap(t, |_| true))?;
        if cleanup.removed != charge.files {
            return Err("unpaid claim".into());
        }
        Ok(wire::Payment {
            packs: charge.packs.to_vec(),
            bytes: charge.bytes,
            depth: charge.depth,
            cleanup,
            replay,
        })
    }

    fn cut(
        &self,
        plan: &Plan<'_>,
        grant: &mut Grant,
        selected: &mut Selection,
        mask: u8,
        mut draining: impl FnMut() -> bool,
    ) -> Result<(Cut, Due)> {
        let s = self.s;
        let start = self.start;
        let prior = &*grant;
        let targets = match mask {
            1 => &self.targets[..1],
            2 => &self.targets[1..],
            _ => &self.targets[..],
        };
        let next = checked(selected.advance(targets))?;
        let mut marks = vec![];
        let mut served = None;
        let before = self.meter.snapshot()?;
        let (g, due, start_ns, end_ns, io, held, entry, held_end_ns) =
            thread::scope(|scope| -> Result<_> {
                let (ready, wait) = mpsc::channel();
                let (go, enter) = mpsc::channel();
                let reader = scope.spawn(move || -> Result<_> {
                    let lease = checked(s.lease(prior))?;
                    ready.send(()).map_err(|_| "selector gone")?;
                    enter.recv_timeout(WAIT).map_err(|_| "no drain")?;
                    let entry = probe(s, prior)?;
                    let held = witness(|k| lease.point(k, 1, Select::Latest, Access::Sector))?;
                    Ok((held, entry, ns(start)))
                });
                wait.recv_timeout(WAIT).map_err(|_| "no old reader")?;
                let initial = traffic::sample()?;
                let start_ns = ns(start);
                let result = plan.publish(
                    mask,
                    |e| {
                        marks.push((format!("{e:?}"), ns(start)));
                        e != Edge::Draining || (go.send(()).is_ok() && draining())
                    },
                    |fresh| {
                        let answer = thread::scope(|t| t.spawn(|| probe(s, fresh)).join());
                        served = Some((answer, ns(start)));
                    },
                );
                let end_ns = ns(start);
                let io = initial.until(traffic::sample()?)?;
                drop(go);
                let (g, due) = result?;
                let (held, entry, held_end_ns) =
                    reader.join().map_err(|_| "held reader panicked")??;
                Ok((g, due, start_ns, end_ns, io, held, entry, held_end_ns))
            })?;
        let (answer, resume_ns) = served.ok_or("no fresh reader")?;
        let serving = answer.map_err(|_| "fresh reader panicked")??;
        let after = self.meter.snapshot()?;
        let stale = probe(s, prior)?;
        let fresh = probe(s, &g)?;
        let installed = identity(s, &g, self.targets)?.map(Some);
        let selected_sha256 = observed(self.dir)?;
        if selected_sha256 != sha(&next.page())
            || serving != fresh
            || held != fresh
            || stale != entry
        {
            return Err("readback selection or grant mismatch".into());
        }
        let retired = match &due {
            Due::Joint(t) => t.charge().files,
            Due::Single(t) => t.charge().files,
        };
        *grant = g;
        *selected = next;
        Ok((
            Cut {
                mask,
                masks: selected.masks().try_into().map_err(|_| "masks")?,
                banks: selected.banks().try_into().map_err(|_| "banks")?,
                selected_sha256,
                installed,
                retired,
                start_ns,
                marks,
                held_end_ns,
                resume_ns,
                end_ns,
                io,
                before,
                after,
                held,
                entry,
                serving,
                stale,
                fresh,
            },
            due,
        ))
    }

    pub(super) fn round(
        &self,
        g: &mut Grant,
        selected: &mut Selection,
        forced: bool,
    ) -> Result<wire::Round> {
        let s = self.s;
        let old = identity(s, g, self.targets)?;
        let plan = match self.kind {
            Wave => Plan::Both(checked(s.reserve(g, self.targets))?),
            kind => Plan::Separate(
                checked(s.reserve_subsets(g, self.targets))?,
                if kind == Held {
                    ReadLease::Held
                } else {
                    ReadLease::Pinned
                },
            ),
        };
        let lead = pair::worker(self.meter, self.start, self.targets[0], Some(old[0]), |h| {
            plan.prepare(0, h)
        })?;
        let mut cuts = vec![];
        let mut tickets = vec![];
        let mut release_ns = None;
        let peer = thread::scope(|scope| -> Result<_> {
            let (reading, wait) = mpsc::channel();
            let (go, resume) = mpsc::channel();
            let w = &plan;
            let peer = scope.spawn(move || {
                pair::worker(self.meter, self.start, self.targets[1], Some(old[1]), |h| {
                    w.prepare(1, |e| {
                        h(e) && (e != Edge::Reading
                            || (reading.send(()).is_ok()
                                && (!forced || resume.recv_timeout(WAIT).is_ok())))
                    })
                })
            });
            wait.recv_timeout(WAIT).map_err(|_| "missing first block")?;
            if self.kind != Wave {
                let mut release = || {
                    release_ns = Some(ns(self.start));
                    go.send(()).is_ok()
                };
                let (c, t) = self.cut(w, g, selected, 1, || {
                    !forced || self.kind != Held || release()
                })?;
                if forced && self.kind == Pinned && (peer.is_finished() || !release()) {
                    return Err("verification not held through delivery".into());
                }
                cuts.push(c);
                tickets.push(t);
            }
            drop(go);
            peer.join().map_err(|_| "verification panicked")?
        })?;
        let mask = if self.kind == Wave { 3 } else { 2 };
        let (c, t) = self.cut(&plan, g, selected, mask, || true)?;
        drop(plan);
        let free_ns = ns(self.start);
        cuts.push(c);
        tickets.push(t);
        let mut payments = vec![];
        for t in tickets {
            payments.push(match t {
                Due::Joint(t) => self.pay(&t)?,
                Due::Single(t) => self.pay(&t)?,
            });
        }
        let total_ns = ns(self.start);
        let remaining = checked(s.outstanding())?;
        if remaining != 0 || checked(s.recover(g))? != 0 {
            return Err("unpaid proof".into());
        }
        Ok(wire::Round {
            forced,
            release_ns,
            workers: [lead, peer],
            cuts,
            payments,
            free_ns,
            total_ns,
            remaining,
        })
    }
}
