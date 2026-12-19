use super::*;
use wire::{Fault, Incident};

struct Trial<'a> {
    owner: &'a Station,
    dir: &'a Path,
    selected: Selection,
    grant: Grant,
    charged: Vec<[u64; 2]>,
    markers: Vec<String>,
    depths: Vec<usize>,
    trace: Vec<(String, u64)>,
    reused: Vec<[u64; 2]>,
    start: Instant,
}

impl Trial<'_> {
    fn note(&mut self, name: &str) {
        self.trace.push((name.into(), ns(self.start)));
    }

    fn depth(&mut self) -> Result<()> {
        self.depths.push(checked(self.owner.outstanding())?);
        Ok(())
    }

    fn admission(&mut self, targets: Targets) -> Result<()> {
        let state = match self.owner.reserve(&self.grant, targets) {
            Ok(_) => "admitted".to_string(),
            Err(e) => format!("{e:?}"),
        };
        self.note(&state);
        Ok(())
    }

    fn prepare(&mut self, work: &Work<'_>) -> Result<()> {
        for j in 0..2 {
            let first = traffic::sample()?;
            checked(work.prepare(j, |_| true))?;
            self.charged.push(first.until(traffic::sample()?)?);
        }
        Ok(())
    }

    fn issue(&mut self, targets: Targets) -> Result<Ticket> {
        let s = self.owner;
        let work = checked(s.reserve(&self.grant, targets))?;
        self.prepare(&work)?;
        let (g, t) = checked(work.publish(|_| true, |_| {}))?;
        drop(work);
        self.grant = g;
        self.selected = checked(self.selected.advance(&targets))?;
        let marker = observed(self.dir)?;
        if marker != sha(&self.selected.page())
            || !matches!(
                probe(s, &self.grant)?.result,
                order::sector::volume::fence::Probe::Answers(_)
            )
        {
            return Err("new view unavailable".into());
        }
        self.markers.push(marker);
        self.note("published");
        self.depth()?;
        Ok(t)
    }

    fn settle(&mut self, t: &Ticket) -> Result<()> {
        let count = checked(self.owner.reap(t, |_| true))?;
        self.note(&format!("removed:{count}"));
        self.depth()
    }

    fn held(&mut self, t: &Ticket, phase: Phase) -> Result<()> {
        let s = self.owner;
        let start = self.start;
        thread::scope(|scope| -> Result<_> {
            let (hold, held) = mpsc::channel();
            let (go, resume) = mpsc::channel();
            let worker = scope.spawn(move || {
                let mut paused = false;
                s.reap(t, |e| {
                    if !paused && e == phase {
                        paused = true;
                        return hold.send((format!("{e:?}"), ns(start))).is_ok()
                            && resume.recv_timeout(Duration::from_secs(60)).is_ok();
                    }
                    true
                })
            });
            self.trace.push(
                held.recv_timeout(Duration::from_secs(15))
                    .map_err(|_| "missing worker")?,
            );
            self.note(&refusal(s.reap(t, |_| true))?);
            self.admission([A[0], C[1]])?;
            let second = self.issue(B)?;
            self.admission(C)?;
            self.settle(&second)?;
            self.admission(C)?;
            self.admission(A)?;
            if worker.is_finished() {
                return Err("first ticket not held".into());
            }
            self.note("release");
            go.send(()).map_err(|_| "missing release")?;
            let count = checked(worker.join().map_err(|_| "worker panicked")?)?;
            self.note(&format!("removed:{count}"));
            self.depth()
        })
    }

    fn replay(&mut self, t: &Ticket, p: &Path) -> Result<()> {
        self.settle(t)?;
        let second = self.issue(A)?;
        self.reused
            .push(checked(self.owner.identity(&self.grant, 0, 0))?);
        self.note(&refusal(self.owner.reap(t, |_| true))?);
        self.reused
            .push(checked(self.owner.identity(&self.grant, 0, 0))?);
        self.settle(&second)?;
        let third = self.issue(A)?;
        self.reused.push(third.charge().packs[0]);
        self.note(&refusal(self.owner.reap(t, |_| true))?);
        self.reused.push(super::super::custody::identity(p)?);
        self.settle(&third)
    }

    fn interrupt(&mut self, fault: Fault) -> Result<()> {
        let s = self.owner;
        let work = checked(s.reserve(&self.grant, B))?;
        self.prepare(&work)?;
        let mut injected = Ok(());
        let outcome = work.publish(
            |e| {
                if fault == Fault::Marker && e == Edge::Staged {
                    let p = self.dir.join("NEXT");
                    injected = mode(&p, 0o600)
                        .and_then(|_| io(fs::write(&p, self.selected.page())))
                        .and_then(|_| mode(&p, 0o400));
                }
                !matches!(
                    (fault, e),
                    (Fault::Draining, Edge::Draining)
                        | (Fault::Published, Edge::Published)
                        | (Fault::Serving, Edge::Serving)
                )
            },
            |_| {},
        );
        injected?;
        self.note(&refusal(outcome)?);
        if matches!(fault, Fault::Published | Fault::Serving) {
            self.selected = checked(self.selected.advance(&B))?;
        }
        self.markers.push(observed(self.dir)?);
        self.depth()
    }
}

pub(super) fn challenge(
    dir: &Path,
    pin: &PinSet<'_>,
    base: &mut Selection,
    fault: Fault,
) -> Result<Incident> {
    use Fault::*;
    let (s, old) = checked(pin.retiring(dir, base))?;
    let mut x = Trial {
        owner: &s,
        dir,
        selected: base.clone(),
        grant: old.clone(),
        charged: vec![],
        markers: vec![],
        depths: vec![],
        trace: vec![],
        reused: vec![],
        start: Instant::now(),
    };
    let file = dir.join(format!("slots/0-0-{}/0.pack", base.banks()[0] & 1));
    let t = x.issue(A)?;
    match fault {
        Held => x.held(&t, Phase::Claimed)?,
        AfterOne => x.held(&t, Phase::Unlinked)?,
        Replay => x.replay(&t, &file)?,
        Revoke => {
            x.grant = checked(s.revoke(&x.grant))?;
            x.note(&refusal(s.reap(&t, |_| true))?);
            x.admission(B)?;
        }
        Swap | Alias => {
            let p = dir.join("substitute");
            if fault == Swap {
                save(&p, &io(fs::read(&file))?)?;
                mode(&p, 0o400)?;
                io(fs::rename(&p, &file))?;
            } else {
                io(fs::hard_link(&file, &p))?;
            }
            x.note(&refusal(s.reap(&t, |_| true))?);
            if fault == Alias {
                io(fs::remove_file(p))?;
            }
            x.admission(B)?;
        }
        Partial | PartialAfter => {
            if fault == PartialAfter {
                x.issue(B)?;
            }
            x.note(&refusal(s.reap(&t, |p| p != Phase::Unlinked))?);
            x.admission(C)?;
        }
        Draining | Published | Serving | Marker => x.interrupt(fault)?,
    }
    let previous = probe(&s, &old)?;
    let live = probe(&s, &x.grant)?;
    let Trial {
        selected,
        charged,
        markers,
        depths,
        trace,
        reused,
        ..
    } = x;
    drop(s);
    let wrong = match fault {
        Draining | Marker => checked(selected.advance(&B))?,
        Published | Serving | Replay => checked(base.advance(&A))?,
        _ => base.clone(),
    };
    let wrong_pin = pin.retiring(dir, &wrong).is_err();
    let (fresh, g) = checked(pin.retiring(dir, &selected))?;
    let expired = probe(&fresh, &old)?;
    let stale_ticket = refusal(fresh.reap(&t, |_| true))?;
    let blocked = matches!(fresh.reserve(&g, C), Err(Failure::Unavailable));
    let recovered = checked(fresh.recover(&g))?;
    let restored = probe(&fresh, &g)?;
    if !wrong_pin || checked(fresh.recover(&g))? != 0 {
        return Err("ambiguous or unpaid recovery".into());
    }
    drop(checked(fresh.reserve(&g, C))?);
    *base = selected;
    Ok(Incident {
        fault,
        charged,
        markers,
        trace,
        depths,
        reused,
        old: previous,
        live,
        wrong_pin,
        expired,
        stale_ticket,
        blocked,
        recovered,
        restored,
    })
}
