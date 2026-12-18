use super::*;
use wire::{Fault, Incident, Probe};

pub(in crate::sector_order::volume) fn probe(owner: &Owner, grant: &Grant) -> Result<Probe> {
    let get = |key| owner.point(grant, key, 1, Select::Latest, Access::Sector);
    match (get(99), get(0)) {
        (Ok(miss), Ok(hit)) => {
            let pair = (miss.selection.document, hit.selection.document);
            if pair.0.is_some() || pair.1.is_none() {
                return Err("wrong witness answers".into());
            }
            Ok(Probe::Answers(sha(&encode(&json!(pair))?)))
        }
        (Err(a), Err(b)) => Ok(Probe::Refusal(format!("{a:?}"), format!("{b:?}"))),
        _ => Err("inconsistent fence".into()),
    }
}

fn replace(file: &Path, bytes: &[u8]) -> Result<()> {
    let pending = file.with_extension("private");
    save(&pending, bytes)?;
    mode(&pending, 0o400)?;
    io(fs::rename(pending, file))?;
    sync(file.parent().ok_or("missing parent")?)
}

fn refused(p: &Probe) -> Result<()> {
    if matches!(p, Probe::Refusal(..)) {
        Ok(())
    } else {
        Err("stale grant succeeded".into())
    }
}

pub(super) fn challenge(dir: &Path, pin: &PinSet<'_>, fault: Fault) -> Result<Incident> {
    use Fault::*;
    let part = dir.join("1");
    let file = part.join("4.pack");
    let old = io(fs::read(&file))?;
    let mut altered = old.clone();
    altered[0] ^= 1;
    let (owner, grant) =
        checked(pin.managed(dir, &[0, 0], true)).map_err(|e| format!("initial bind: {e}"))?;
    let before = probe(&owner, &grant)?;
    if !matches!(before, Probe::Answers(_)) {
        return Err("missing live grant".into());
    }
    let start = Instant::now();
    let switch = if matches!(fault, Interrupted | Renew | BadRenewal | Sibling) {
        Some(checked(owner.withdraw(&grant, 1))?)
    } else {
        None
    };
    let rotated = if fault == Revoke {
        Some(checked(owner.rotate(&grant))?)
    } else {
        None
    };
    let withdrawn_ns = if switch.is_some() || rotated.is_some() {
        ns(start)
    } else {
        0
    };
    let undo = part.join("backup");
    let extra = dir.join("away");
    let sibling = dir.join("0/4.pack");
    match fault {
        Overwrite => {
            let mtime = io(io(file.metadata())?.modified())?;
            mode(&file, 0o600)?;
            io(fs::write(&file, &altered))?;
            io(io(File::open(&file))?.set_modified(mtime))?;
            mode(&file, 0o400)?;
        }
        Unlink => io(fs::remove_file(&file))?,
        Permission => mode(&file, 0o600)?,
        Alias => io(fs::hard_link(&file, &undo))?,
        Move => io(fs::rename(&part, &extra))?,
        Swap | Interrupted | Renew => replace(&file, &old)?,
        BadRenewal => replace(&file, &altered)?,
        Sibling => {
            mode(&sibling, 0o600)?;
            mode(&sibling, 0o400)?;
        }
        WatchLoss => checked(owner.retire())?,
        Revoke => {}
    }
    let changed_sha256 = if matches!(fault, Move | Unlink) {
        String::new()
    } else {
        sha(&io(fs::read(&file))?)
    };
    let during = probe(&owner, &grant)?;
    refused(&during)?;
    let mut renewal_ns = 0;
    let mut checked_bytes = 0;
    let (status, after) = if let Some(switch) = switch {
        if fault == Interrupted {
            checked(owner.retire())?;
            if owner.renew(switch).is_ok() {
                return Err("interrupted owner renewed".into());
            }
            ("interrupted".into(), probe(&owner, &grant)?)
        } else {
            let start = Instant::now();
            let outcome = owner.renew(switch);
            renewal_ns = ns(start);
            match outcome {
                Ok(renewal) if fault == Renew => {
                    checked_bytes = renewal.checked_bytes;
                    refused(&probe(&owner, &grant)?)?;
                    ("renewed".into(), probe(&owner, &renewal.grant)?)
                }
                Err(e) if fault != Renew => (format!("{e:?}"), probe(&owner, &grant)?),
                _ => return Err("wrong renewal outcome".into()),
            }
        }
    } else if let Some(fresh) = rotated {
        ("rotated".into(), probe(&owner, &fresh)?)
    } else {
        ("refused".into(), probe(&owner, &grant)?)
    };
    if matches!(fault, Renew | Revoke) {
        if before != after {
            return Err("new generation changed answers".into());
        }
    } else {
        refused(&after)?;
    }
    match fault {
        Overwrite | BadRenewal | Unlink => replace(&file, &old)?,
        Permission => mode(&file, 0o400)?,
        Alias => io(fs::remove_file(undo))?,
        Move => io(fs::rename(extra, part))?,
        _ => {}
    }
    refused(&probe(&owner, &grant)?)?;
    drop(owner);
    let start = Instant::now();
    let (reader, current) =
        checked(pin.managed(dir, &[0, 0], true)).map_err(|e| format!("restored bind: {e}"))?;
    let restart_ns = ns(start);
    let stale = probe(&reader, &grant)?;
    refused(&stale)?;
    let restored = probe(&reader, &current)?;
    if restored != before {
        return Err("owner restart changed observation".into());
    }
    Ok(Incident {
        fault,
        before,
        during,
        after,
        stale,
        restored,
        changed_sha256,
        status,
        withdrawn_ns,
        renewal_ns,
        checked_bytes,
        restart_ns,
    })
}
