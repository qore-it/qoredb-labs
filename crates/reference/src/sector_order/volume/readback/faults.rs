use super::*;
use std::{sync::mpsc, thread, time::Duration};

const TARGETS: [(usize, usize); 2] = [(0, 1), (1, 2)];

pub(super) fn challenge(
    dir: &Path,
    pin: &PinSet<'_>,
    base: &mut Selection,
    fault: wire::Fault,
) -> Result<wire::Incident> {
    use wire::Fault::*;
    let (s, original) = checked(pin.admitting(dir, base, Admission::Pool))?;
    let work = checked(s.reserve_subsets(&original, TARGETS))?;
    let start = Instant::now();
    let before = traffic::sample()?;
    checked(work.prepare(0, ReadLease::Pinned, |_| true))?;
    let io0 = before.until(traffic::sample()?)?;
    let mut charge = [io0, [0; 2], [0; 2]];
    let mut latest = original.clone();
    let mut first_ticket = None;
    let mut trace: Vec<(String, u64)> = vec![];
    let mut first = String::new();
    let mut peer = String::new();
    let mut retry: Option<String> = None;
    thread::scope(|scope| -> Result<_> {
        let (reading_tx, reading_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let peer_work = &work;
        let worker = scope.spawn(move || -> Result<_> {
            let before = traffic::sample()?;
            let mut paused = false;
            let mut checked_at = None;
            let result = peer_work.prepare(1, ReadLease::Pinned, |edge| {
                if !paused && edge == Edge::Reading {
                    paused = true;
                    return reading_tx.send(ns(start)).is_ok()
                        && release_rx.recv_timeout(Duration::from_secs(60)).is_ok();
                }
                if edge == Edge::Checked {
                    checked_at = Some(ns(start));
                }
                true
            });
            let after = traffic::sample()?;
            Ok((result, checked_at, before.until(after)?))
        });
        let reading = reading_rx
            .recv_timeout(Duration::from_secs(15))
            .map_err(|_| "missing peer reading")?;
        trace.push(("Reading".into(), reading));
        let before = traffic::sample()?;
        let stop = match fault {
            Staged => Some(Edge::Staged),
            Published => Some(Edge::Published),
            Serving => Some(Edge::Serving),
            _ => None,
        };
        let mut interrupted = false;
        let outcome = work.select(
            0,
            |edge| {
                trace.push((format!("{edge:?}"), ns(start)));
                if stop == Some(edge) {
                    interrupted = true;
                    false
                } else {
                    true
                }
            },
            |_| {},
        );
        charge[2] = before.until(traffic::sample()?)?;
        let stopped = stop.is_some();
        match outcome {
            Ok((grant, ticket)) => {
                if stopped || interrupted {
                    return Err("unexpected selection".into());
                }
                first = "Selected".into();
                latest = grant.clone();
                first_ticket = Some(ticket);
                let witness = probe(&s, &grant)?;
                if !matches!(
                    witness.result,
                    order::sector::volume::fence::Probe::Answers(_)
                ) {
                    return Err("first selection unanswered".into());
                }
                trace.push(("Answered".into(), ns(start)));
                if matches!(fault, Standby | Donor) {
                    if fault == Standby {
                        let bank = 1 - ((base.banks()[1] >> 2) & 1);
                        let extra = dir.join(format!("slots/1-2-{bank}/extra"));
                        io(fs::File::create_new(&extra))?;
                        io(fs::remove_file(&extra))?;
                    } else {
                        let extra = dir.join("alias");
                        let donor = dir.join(format!("slots/1-0-{}/0.pack", base.banks()[1] & 1));
                        io(fs::hard_link(&donor, &extra))?;
                        io(fs::remove_file(&extra))?;
                    }
                }
            }
            Err(e) => {
                if !stopped || !interrupted {
                    return Err(format!("unexpected refusal: {e:?}"));
                }
                first = format!("{e:?}");
            }
        }
        trace.push(("Release".into(), ns(start)));
        release_tx.send(()).map_err(|_| "missing peer release")?;
        let (peer_result, checked_at, peer_io) = worker.join().map_err(|_| "peer panicked")??;
        charge[1] = peer_io;
        if let Some(at) = checked_at {
            trace.push(("Checked".into(), at));
        }
        peer = match peer_result {
            Ok(_) => "Prepared".into(),
            Err(e) => format!("{e:?}"),
        };
        Ok(())
    })?;
    if fault == Revoke {
        drop(work);
        let rotated = checked(s.revoke(&latest))?;
        let ticket = first_ticket.as_ref().ok_or("missing first ticket")?;
        retry = Some(refusal(s.reap(ticket, |_| true))?);
        latest = rotated;
    } else {
        if matches!(fault, Standby | Donor) {
            retry = Some(refusal(work.select(1, |_| true, |_| {}))?);
        }
        drop(work);
    }
    let old = probe(&s, &original)?;
    let current = probe(&s, &latest)?;
    let selected_sha = observed(dir)?;
    let next_path = dir.join("NEXT");
    let next = if io(next_path.try_exists())? {
        Some(sha(&io(fs::read(&next_path))?))
    } else {
        None
    };
    drop(s);
    let after = checked(base.advance(&TARGETS[..1]))?;
    let (cut, wrong) = if fault == Staged {
        (base.clone(), after)
    } else {
        (after, base.clone())
    };
    if selected_sha != sha(&cut.page()) {
        return Err("selection mismatch".into());
    }
    let wrong_pin = pin.admitting(dir, &wrong, Admission::Pool).is_err();
    let (fresh, g) = checked(pin.admitting(dir, &cut, Admission::Pool))?;
    let expired = probe(&fresh, &original)?;
    let stale_ticket = match &first_ticket {
        Some(t) => Some(refusal(fresh.reap(t, |_| true))?),
        None => None,
    };
    let blocked = refusal(fresh.reserve_subsets(&g, TARGETS))? == "Unavailable";
    let recovered = checked(fresh.recover(&g))?;
    let repeated = checked(fresh.recover(&g))?;
    let restored = probe(&fresh, &g)?;
    if !wrong_pin
        || !blocked
        || recovered != 6
        || repeated != 0
        || !matches!(
            restored.result,
            order::sector::volume::fence::Probe::Answers(_)
        )
    {
        return Err("incomplete recovery".into());
    }
    *base = cut;
    Ok(wire::Incident {
        fault,
        trace,
        io: charge,
        peer,
        first,
        retry,
        selected: selected_sha,
        next,
        old,
        current,
        stale_ticket,
        wrong_pin,
        expired,
        blocked,
        recovered,
        restored,
    })
}
