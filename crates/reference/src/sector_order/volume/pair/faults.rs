use super::*;
use wire::{Fault, Incident};

fn prepare(pair: &Pair<'_>, index: usize) -> Result<[u64; 2]> {
    let first = traffic::sample()?;
    checked(pair.prepare(index, |_| true))?;
    first.until(traffic::sample()?)
}

fn touch(p: &Path) -> Result<()> {
    mode(p, 0o600)?;
    mode(p, 0o400)
}

pub(super) fn challenge(
    dir: &Path,
    pin: &PinSet<'_>,
    base: &mut Selection,
    fault: Fault,
) -> Result<Incident> {
    use Fault::*;
    let targets = match fault {
        Donor => [(0, 1), (0, 4)],
        Key => [(0, 0), (0, 1)],
        Spare => [(0, 4), (0, 0)],
        _ => [(0, 0), (1, 0)],
    };
    let (s, original) = checked(pin.paired(dir, base, true))?;
    let mut latest = original.clone();
    let pair = checked(s.reserve(&original, targets))?;
    let mut charged = [prepare(&pair, 0)?, [0; 2]];
    if fault != Unready {
        charged[1] = prepare(&pair, 1)?;
    }
    let staged = dir.join(format!("slots/1-0-{}/0.pack", 1 - (base.banks()[1] & 1)));
    if fault == Damage {
        touch(&staged)?;
    }
    if fault == Revoked {
        latest = checked(s.rotate(&original))?;
    }
    let mut attempts = vec![];
    let schedule: &[u8] = match fault {
        Donor | Key | Spare | Damage | Unready => &[3, 1, 2],
        LateDamage | Active => &[1, 2],
        Partial => &[1],
        _ => &[3],
    };
    for &mask in schedule {
        if mask == 2 {
            match fault {
                Unready => charged[1] = prepare(&pair, 1)?,
                LateDamage => touch(&staged)?,
                Active => touch(&dir.join(format!("slots/1-0-{}/0.keys", base.banks()[1] & 1)))?,
                _ => {}
            }
        }
        let mut injected = Ok(());
        let mut interrupted = false;
        let result = pair.select(
            mask,
            |edge| {
                if fault == Selector && edge == Edge::Staged {
                    let p = dir.join("NEXT");
                    injected = io(fs::read(&p)).and_then(|mut bytes| {
                        bytes[104] ^= 1;
                        mode(&p, 0o600)?;
                        io(fs::write(&p, bytes))?;
                        mode(&p, 0o400)
                    });
                }
                interrupted = matches!(
                    (fault, edge),
                    (Drain, Edge::Draining)
                        | (Published | Partial, Edge::Published)
                        | (Serving, Edge::Serving)
                );
                !interrupted
            },
            |_| {},
        );
        injected?;
        let status = match result {
            Ok((g, _)) => {
                latest = g;
                "selected".into()
            }
            Err(e) => format!("{e:?}"),
        };
        if interrupted != matches!(fault, Drain | Published | Partial | Serving) {
            return Err("missed interruption".into());
        }
        attempts.push((mask, status));
    }
    drop(pair);
    let old = probe(&s, &original)?;
    let latest = probe(&s, &latest)?;
    drop(s);
    let either = base.next(targets[0].0, targets[0].1);
    let (chosen, wrong) = match fault {
        Revoked | Drain | Selector => (base.clone(), checked(either)?),
        Published | Serving => (checked(base.advance(&targets))?, checked(either)?),
        Unready => (
            checked(checked(either.clone())?.next(1, 0))?,
            checked(either)?,
        ),
        _ => (checked(either)?, base.clone()),
    };
    let marker = observed(dir)?;
    let rejected_pin = pin.paired(dir, &wrong, true).is_err();
    let (live, g) = checked(pin.paired(dir, &chosen, true))?;
    let expired = probe(&live, &original)?;
    let blocked = matches!(
        live.reserve(&g, [(0, 0), (1, 0)]),
        Err(Failure::Unavailable)
    );
    let cleaned = checked(live.collect(&g))?;
    let restored = probe(&live, &g)?;
    if marker != sha(&chosen.page()) || !rejected_pin || checked(live.collect(&g))? != 0 {
        return Err("recovery failed".into());
    }
    drop(checked(live.reserve(&g, [(0, 0), (1, 0)]))?);
    *base = chosen;
    Ok(Incident {
        fault,
        attempts,
        charged,
        marker,
        old,
        latest,
        expired,
        restored,
        rejected_pin,
        blocked,
        cleaned,
    })
}
