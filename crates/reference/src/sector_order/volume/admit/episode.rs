use super::*;
use Case::*;
use wire::{Attempt, Cleanup, Episode, Id, Slot};

fn inventory(dir: &Path, selected: &Selection) -> Result<Vec<Slot>> {
    let mut slots = vec![];
    for (volume, &bits) in selected.banks().iter().enumerate() {
        for role in 0..5 {
            let bank = 1 - ((bits >> role) & 1);
            let path = dir.join(format!("slots/{volume}-{role}-{bank}"));
            let mut files = 0;
            let mut bytes = 0;
            for f in io(fs::read_dir(&path))? {
                let m = io(io(f)?.metadata())?;
                if !m.is_file() {
                    return Err("non-file in bank".into());
                }
                files += 1;
                bytes += m.len();
            }
            if files > 0 {
                let pack = custody::identity(&path.join(format!("{role}.pack")))?;
                slots.push(Slot {
                    volume,
                    role,
                    bank,
                    pack,
                    files,
                    bytes,
                });
            }
        }
    }
    Ok(slots)
}

fn admission(s: &Station, g: &Grant, targets: Targets) -> String {
    match s.reserve(g, targets) {
        Ok(_) => "Admitted".into(),
        Err(e) => format!("{e:?}"),
    }
}

struct Trial<'a> {
    dir: &'a Path,
    owner: &'a Station,
    meter: &'a Meter,
    grant: Grant,
    start: Instant,
    workers: Vec<order::sector::volume::pair::Worker>,
    attempts: Vec<Attempt>,
    cleanups: Vec<Cleanup>,
}

impl Trial<'_> {
    fn prepare(&mut self, w: &Work<'_>, targets: Targets) -> Result<()> {
        let old = identity(self.owner, &self.grant, targets)?;
        for (j, t) in targets.into_iter().enumerate() {
            self.workers.push(pair::worker(
                self.meter,
                self.start,
                t,
                Some(old[j]),
                |hook| w.prepare(j, hook),
            )?);
        }
        Ok(())
    }

    fn publish(&mut self, w: &Work<'_>, stop: Option<Edge>) -> Result<Option<Ticket>> {
        let mut marks = vec![];
        let before = traffic::sample()?;
        let op = w.publish(
            |phase| {
                marks.push(format!("{phase:?}"));
                stop != Some(phase)
            },
            |_| {},
        );
        let io_count = before.until(traffic::sample()?)?;
        let prior = probe(self.owner, &self.grant)?;
        let (result, ticket, fresh) = match op {
            Ok((g, t)) => {
                self.grant = g;
                (
                    "Published".into(),
                    Some(t),
                    Some(probe(self.owner, &self.grant)?),
                )
            }
            Err(e) => (format!("{e:?}"), None, None),
        };
        let claim = ticket.as_ref().map(|v| {
            let c = v.charge();
            (c.packs, c.files, c.bytes)
        });
        let next = self.dir.join("NEXT");
        self.attempts.push(Attempt {
            result,
            marks,
            io: io_count,
            depth: checked(self.owner.outstanding())?,
            claim,
            marker: observed(self.dir)?,
            next: if io(next.try_exists())? {
                Some(sha(&io(fs::read(next))?))
            } else {
                None
            },
            prior,
            fresh,
        });
        Ok(ticket)
    }

    fn issue(&mut self, targets: Targets) -> Result<Ticket> {
        let s = self.owner;
        let w = checked(s.reserve(&self.grant, targets))?;
        self.prepare(&w, targets)?;
        self.publish(&w, None)?
            .ok_or("missing initial claim".into())
    }

    fn reclaim(&mut self, t: &Ticket, job: usize, partial: bool) -> Result<()> {
        let mut marks = vec![];
        let before = traffic::sample()?;
        let status = self.owner.reap(t, |p| {
            marks.push(format!("{p:?}"));
            !partial || p != Phase::Unlinked
        });
        let io = before.until(traffic::sample()?)?;
        let result = match status {
            Ok(n) => format!("removed:{n}"),
            Err(e) => format!("{e:?}"),
        };
        self.cleanups.push(Cleanup {
            job,
            result,
            marks,
            io,
            depth: checked(self.owner.outstanding())?,
        });
        Ok(())
    }
}

fn disturb(dir: &Path, case: Case, cut: &Selection) -> Result<Option<Id>> {
    let tmp = dir.join("altered");
    let path = match case {
        Replaced => {
            let bank = 1 - ((cut.banks()[0] >> 4) & 1);
            let path = dir.join(format!("slots/0-4-{bank}/4.pack"));
            save(&tmp, &io(fs::read(&path))?)?;
            mode(&tmp, 0o400)?;
            io(fs::rename(&tmp, &path))?;
            path
        }
        Donor => {
            let bank = cut.banks()[0] & 1;
            let path = dir.join(format!("slots/0-0-{bank}/0.pack"));
            io(fs::hard_link(&path, &tmp))?;
            io(fs::remove_file(tmp))?;
            path
        }
        _ => return Ok(None),
    };
    Ok(Some(custody::identity(&path)?))
}

pub(super) fn run(
    dir: &Path,
    pin: &PinSet<'_>,
    selected: &mut Selection,
    meter: &Meter,
    policy: Admission,
    case: Case,
) -> Result<Episode> {
    let (s, grant) = checked(pin.admitting(dir, selected, policy))?;
    let mut x = Trial {
        dir,
        owner: &s,
        meter,
        grant,
        start: Instant::now(),
        workers: vec![],
        attempts: vec![],
        cleanups: vec![],
    };
    let a = x.issue(A)?;
    let b = x.issue(B)?;
    let before = checked(checked(selected.advance(&A))?.advance(&B))?;
    let after = checked(before.advance(&C))?;
    let conflict = refusal(s.reserve(&x.grant, [A[0], D[1]]))?;
    let mut changed = None;
    let (third, peak) = if case == Control {
        (refusal(s.reserve(&x.grant, C))?, inventory(dir, &before)?)
    } else {
        let w = checked(s.reserve(&x.grant, C))?;
        x.prepare(&w, C)?;
        if policy == Admission::Split && x.publish(&w, None)?.is_some() {
            return Err("unreserved publication".into());
        }
        let peak = inventory(dir, &before)?;
        if case != Waiting {
            if case == Failed {
                x.reclaim(&a, 0, true)?;
            }
            if policy == Admission::Split || matches!(case, Replaced | Donor | Failed) {
                x.reclaim(&b, 1, false)?;
            }
            changed = disturb(dir, case, &before)?;
            let stop = match case {
                Staged => Some(Edge::Staged),
                Published => Some(Edge::Published),
                Serving => Some(Edge::Serving),
                _ => None,
            };
            let published = x.publish(&w, stop)?.is_some();
            if published != (case == Resume) {
                return Err("unexpected admission result".into());
            }
        }
        ("Admitted".into(), peak)
    };
    let (cut, wrong) = if matches!(case, Resume | Published | Serving) {
        (after, before)
    } else {
        (before, after)
    };
    if observed(dir)? != sha(&cut.page()) {
        return Err("unexpected selection".into());
    }
    let fourth = admission(&s, &x.grant, D);
    let debt = inventory(dir, &cut)?;
    let Trial {
        grant,
        workers,
        attempts,
        cleanups,
        ..
    } = x;
    drop(s);
    let narrow_refused = pin.retiring(dir, &cut).is_err();
    let wrong_pin = pin.admitting(dir, &wrong, policy).is_err();
    let (fresh, g) = checked(pin.admitting(dir, &cut, policy))?;
    let expired = probe(&fresh, &grant)?;
    let stale_ticket = refusal(fresh.reap(&a, |_| true))?;
    let blocked = refusal(fresh.reserve(&g, D))?;
    let recovered = checked(fresh.recover(&g))?;
    let repeated = checked(fresh.recover(&g))?;
    let restored = probe(&fresh, &g)?;
    let mut installed = vec![];
    for pair in [A, B, C].into_iter().take(workers.len() / 2) {
        installed.extend(identity(&fresh, &g, pair)?);
    }
    drop(checked(fresh.reserve(&g, D))?);
    if !inventory(dir, &cut)?.is_empty() || io(dir.join("NEXT").try_exists())? {
        return Err("unreconciled admission".into());
    }
    *selected = cut;
    Ok(Episode {
        case,
        workers,
        attempts,
        conflict,
        third,
        peak,
        cleanups,
        changed,
        fourth,
        debt,
        narrow_refused,
        wrong_pin,
        expired,
        stale_ticket,
        blocked,
        recovered,
        repeated,
        restored,
        selected: observed(dir)?,
        installed,
    })
}
