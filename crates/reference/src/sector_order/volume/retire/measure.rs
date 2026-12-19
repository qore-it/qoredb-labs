use super::*;

pub(super) struct Run<'a> {
    pub dir: &'a Path,
    pub owner: &'a Station,
    pub meter: &'a Meter,
    pub queued: bool,
}

pub(in crate::sector_order::volume) fn reclaim<const N: usize>(
    s: &Station,
    t: &Ticket<N>,
    start: Instant,
) -> Result<wire::Cleanup> {
    let mut marks = vec![];
    let before = traffic::sample()?;
    let start_ns = ns(start);
    let removed = checked(s.reap(t, |p| {
        marks.push((format!("{p:?}"), ns(start)));
        true
    }))?;
    let done_ns = ns(start);
    let io = before.until(traffic::sample()?)?;
    Ok(wire::Cleanup {
        start_ns,
        marks,
        done_ns,
        io,
        removed,
    })
}

struct Pending {
    ticket: Ticket,
    cut: prior::Cut,
    free_ns: u64,
    inline: Option<wire::Cleanup>,
}

impl Run<'_> {
    fn select(
        &self,
        work: Work<'_>,
        g: &mut Grant,
        targets: Targets,
        next: &Selection,
        start: Instant,
    ) -> Result<Pending> {
        let s = self.owner;
        let mut marks = vec![];
        let mut served = None;
        let before = self.meter.snapshot()?;
        let prior = &*g;
        let (new, ticket, start_ns, end_ns, io, held, entry, held_end_ns, inline, free_ns) =
            thread::scope(|scope| -> Result<_> {
                let (ready, wait) = mpsc::channel();
                let (release, drain) = mpsc::channel();
                let reader = scope.spawn(move || -> Result<_> {
                    let lease = checked(s.lease(prior))?;
                    ready.send(()).map_err(|_| "writer gone")?;
                    drain
                        .recv_timeout(Duration::from_secs(30))
                        .map_err(|_| "missing drain")?;
                    let entry = probe(s, prior)?;
                    let held = witness(|k| lease.point(k, 1, Select::Latest, Access::Sector))?;
                    Ok((held, entry, ns(start)))
                });
                wait.recv_timeout(Duration::from_secs(15))
                    .map_err(|_| "missing reader")?;
                let first = traffic::sample()?;
                let start_ns = ns(start);
                let chosen = work.publish(
                    |e| {
                        marks.push((format!("{e:?}"), ns(start)));
                        e != Edge::Draining || release.send(()).is_ok()
                    },
                    |fresh| {
                        let response = thread::scope(|t| {
                            t.spawn(|| probe(s, fresh))
                                .join()
                                .map_err(|_| "probe panicked".to_string())
                                .and_then(|p| p)
                        });
                        served = Some((response, ns(start)));
                    },
                );
                let end_ns = ns(start);
                let io = first.until(traffic::sample()?)?;
                drop(release);
                let (new, ticket) = checked(chosen)?;
                let inline = if self.queued {
                    None
                } else {
                    Some(reclaim(s, &ticket, start)?)
                };
                drop(work);
                let free_ns = ns(start);
                let (held, entry, held_end_ns) = reader.join().map_err(|_| "reader panicked")??;
                Ok((
                    new,
                    ticket,
                    start_ns,
                    end_ns,
                    io,
                    held,
                    entry,
                    held_end_ns,
                    inline,
                    free_ns,
                ))
            })?;
        let after = self.meter.snapshot()?;
        let (answer, resume_ns) = served.ok_or("missing grant")?;
        let serving = answer?;
        let fresh = probe(s, &new)?;
        let stale = probe(s, g)?;
        let installed = identity(s, &new, targets)?.map(Some);
        let selected_sha256 = observed(self.dir)?;
        if selected_sha256 != sha(&next.page())
            || held.result != fresh.result
            || serving != fresh
            || entry != stale
        {
            return Err("selection or service mismatch".into());
        }
        *g = new;
        let cut = prior::Cut {
            mask: 3,
            masks: next.masks().try_into().map_err(|_| "mask")?,
            banks: next.banks().try_into().map_err(|_| "banks")?,
            selected_sha256,
            installed,
            retired: ticket.charge().files,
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
        };
        Ok(Pending {
            ticket,
            cut,
            free_ns,
            inline,
        })
    }

    pub(super) fn window(
        &self,
        schedule: [Targets; 2],
        sel: &mut Selection,
        g: &mut Grant,
    ) -> Result<wire::Window> {
        let start = Instant::now();
        let s = self.owner;
        let events = thread::scope(|scope| -> Result<Vec<_>> {
            let mut pending = vec![];
            for targets in schedule {
                let begin_ns = ns(start);
                let old = identity(s, g, targets)?;
                let work = checked(s.reserve(g, targets))?;
                let gate = Barrier::new(2);
                let workers = thread::scope(|t| -> Result<_> {
                    let lane = |i: usize| {
                        gate.wait();
                        worker(self.meter, start, targets[i], Some(old[i]), |hook| {
                            work.prepare(i, hook)
                        })
                    };
                    let a = t.spawn(move || lane(0));
                    let b = lane(1)?;
                    Ok([a.join().map_err(|_| "preparer panicked")??, b])
                })?;
                *sel = checked(sel.advance(&targets))?;
                let turn = self.select(work, g, targets, sel, start)?;
                let job = if self.queued {
                    let ticket = turn.ticket.clone();
                    Some(scope.spawn(move || reclaim(s, &ticket, start)))
                } else {
                    None
                };
                pending.push((begin_ns, workers, turn, job));
            }
            let mut events = vec![];
            for (begin_ns, workers, turn, job) in pending {
                let cleanup = match job {
                    Some(j) => j.join().map_err(|_| "reaper panicked")??,
                    None => turn.inline.ok_or("missing inline cleanup")?,
                };
                let charge = turn.ticket.charge();
                let replay = refusal(s.reap(&turn.ticket, |_| true))?;
                if cleanup.removed != charge.files {
                    return Err("unpaid retirement".into());
                }
                events.push(wire::Event {
                    begin_ns,
                    workers,
                    cut: turn.cut,
                    packs: charge.packs,
                    bytes: charge.bytes,
                    depth: charge.depth,
                    free_ns: turn.free_ns,
                    cleanup,
                    replay,
                });
            }
            Ok(events)
        })?;
        let total_ns = ns(start);
        let outstanding = checked(s.outstanding())?;
        if outstanding != 0 || checked(s.recover(g))? != 0 {
            return Err("unsettled queue".into());
        }
        let mut sweeps = vec![];
        for work in WORK {
            sweeps.push(columns::exercise(self.meter, work, 512, |k, c, t, a| {
                checked(checked(s.lease(g))?.point(k, c, t, a))
            })?);
        }
        Ok(wire::Window {
            events,
            total_ns,
            outstanding,
            sweeps,
        })
    }
}
