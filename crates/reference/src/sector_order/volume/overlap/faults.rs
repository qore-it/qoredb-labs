use super::*;
use data::{Fault, Incident};

fn touch(path: &Path) -> Result<()> {
    mode(path, 0o600)?;
    mode(path, 0o400)
}

fn damage(path: &Path) -> Result<()> {
    let mut bytes = io(fs::read(path))?;
    bytes[0] ^= 1;
    mode(path, 0o600)?;
    io(fs::write(path, bytes))?;
    mode(path, 0o400)
}

pub(super) fn challenge(
    dir: &Path,
    pin: &PinSet<'_>,
    current: &mut Selection,
    fault: Fault,
) -> Result<Incident> {
    use Fault::*;
    let next = checked(current.next(1, 0))?;
    let target = dir.join(format!("slots/1-0-{}", next.banks()[1] & 1));
    let pack = target.join("0.pack");
    let alias = dir.join("alias");
    let (s, g) = checked(pin.exchange(dir, current, true))?;
    let at = match fault {
        Revoked | BadPack | BadKey | BadRoot => Edge::Staged,
        Sibling => Edge::Reading,
        Swap | Alias => Edge::Checked,
        Permission | Selector => Edge::Locked,
        Drain => Edge::Draining,
        Published => Edge::Published,
        Serving => Edge::Serving,
    };
    let mut injected = None;
    let failed = s
        .repair(&g, 1, 0, Schedule::Early, |e| {
            if e != at {
                return true;
            }
            injected = Some(match fault {
                Revoked => checked(s.rotate(&g)).map(|_| ()),
                BadPack => damage(&pack),
                BadKey => damage(&target.join("0.keys")),
                BadRoot => damage(&target.join("0.root")),
                Swap => io(fs::read(&pack))
                    .and_then(|raw| save(&alias, &raw))
                    .and_then(|_| mode(&alias, 0o400))
                    .and_then(|_| io(fs::rename(&alias, &pack))),
                Alias => io(fs::hard_link(&pack, &alias)),
                Permission => touch(&pack),
                Sibling => touch(&dir.join("slots/0-0-1/0.keys")),
                Selector => damage(&dir.join("NEXT")),
                Drain | Published | Serving => Ok(()),
            });
            !matches!(fault, Drain | Published | Serving)
        })
        .err()
        .ok_or("unexpected success")?;
    injected.ok_or("missed injection")??;
    let old = probe(&s, &g)?;
    drop(s);
    if fault == Alias {
        io(fs::remove_file(alias))?;
    }
    let selected_sha256 = observed(dir)?;
    let changed = matches!(fault, Published | Serving);
    let (chosen, other) = if changed {
        (&next, &*current)
    } else {
        (&*current, &next)
    };
    let rejected_pin = pin.exchange(dir, other, true).is_err();
    if !rejected_pin || selected_sha256 != sha(&chosen.page()) {
        return Err("ambiguous selection".into());
    }
    let (s, fresh) = checked(pin.exchange(dir, chosen, true))?;
    let expired = probe(&s, &g)?;
    let blocked = matches!(
        s.repair(&fresh, 1, 0, Schedule::Early, |_| true),
        Err(Failure::Unavailable)
    );
    let cleaned = checked(s.collect(&fresh))?;
    if !blocked || cleaned != 3 || checked(s.collect(&fresh))? != 0 {
        return Err("retirement debt".into());
    }
    let restored = probe(&s, &fresh)?;
    if changed {
        *current = next;
    }
    Ok(Incident {
        fault,
        at: format!("{at:?}"),
        result: format!("{failed:?}"),
        selected_sha256,
        old,
        expired,
        restored,
        rejected_pin,
        blocked,
        cleaned,
    })
}
