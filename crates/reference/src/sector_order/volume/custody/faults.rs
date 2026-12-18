use super::*;
use data::{Fault, Incident};

fn reader(owner: &Owner, g: &Grant) -> Result<prior::Probe> {
    std::thread::scope(|s| {
        s.spawn(|| refused(owner, g))
            .join()
            .map_err(|_| "reader failed")?
    })
}

fn touch(p: &Path) -> Result<()> {
    mode(p, 0o600)?;
    mode(p, 0o400)
}

pub(super) fn challenge(dir: &Path, pin: &PinSet<'_>, fault: Fault) -> Result<Incident> {
    use Fault::*;
    let file = dir.join("1/4.pack");
    let stage_path = dir.parent().ok_or("missing stage")?.join("stage");
    let (owner, g) = checked(pin.managed(dir, &[0, 0], true))?;
    let initial = probe(&owner, &g)?;
    let plan = checked(owner.rebuild(&g, 1, 4))?;
    let clean = plan.bytes().to_vec();
    let mut bad = clean.clone();
    bad[0] ^= 1;
    stage(&stage_path, if fault == BadPack { &bad } else { &clean })?;
    let readback = matches!(
        fault,
        Swap | Alias | Overwrite | Unlink | Sibling | Interrupt
    );
    let (result, concurrent) = if fault == Revoked {
        let fresh = checked(owner.rotate(&g))?;
        let stale = owner
            .isolate(&fresh, plan)
            .err()
            .ok_or("revoked build applied")?;
        if probe(&owner, &fresh)? != initial {
            return Err("new grant unavailable".into());
        }
        io(fs::remove_file(&stage_path))?;
        (format!("{stale:?}"), reader(&owner, &g)?)
    } else {
        let ticket = checked(owner.isolate(&g, plan))?;
        publish(&stage_path, &file)?;
        if !readback {
            match fault {
                Donor => touch(&dir.join("1/0.pack"))?,
                Spare => touch(&dir.join("1/3.pack"))?,
                Key => touch(&dir.join("1/0.keys"))?,
                Root => touch(&dir.join("1/0.root"))?,
                BadPack => {}
                _ => unreachable!(),
            }
            let p = reader(&owner, &g)?;
            let err = owner
                .readback(ticket, Policy::Live)
                .err()
                .ok_or("damaged readback succeeded")?;
            (format!("{err:?}"), p)
        } else {
            let ready = checked(owner.readback(ticket, Policy::Live))?;
            match fault {
                Swap => {
                    stage(&stage_path, &clean)?;
                    publish(&stage_path, &file)?;
                }
                Alias => io(fs::hard_link(&file, &stage_path))?,
                Overwrite => {
                    mode(&file, 0o600)?;
                    io(fs::write(&file, &bad))?;
                    mode(&file, 0o400)?;
                }
                Unlink => io(fs::remove_file(&file))?,
                Sibling => touch(&dir.join("0/4.pack"))?,
                Interrupt => checked(owner.retire())?,
                _ => unreachable!(),
            }
            let p = reader(&owner, &g)?;
            let err = owner
                .install(ready)
                .err()
                .ok_or("stale verification installed")?;
            (format!("{err:?}"), p)
        }
    };
    let after = refused(&owner, &g)?;
    let changed_sha256 = if fault == Unlink {
        String::new()
    } else {
        sha(&io(fs::read(&file))?)
    };
    drop(owner);
    match fault {
        Alias => io(fs::remove_file(stage_path))?,
        BadPack | Overwrite | Unlink => {
            stage(&stage_path, &clean)?;
            publish(&stage_path, &file)?;
        }
        _ => {}
    }
    let (renewed, next) = checked(pin.managed(dir, &[0, 0], true))?;
    refused(&renewed, &g)?;
    let restored = probe(&renewed, &next)?;
    if restored != initial {
        return Err("restart witness changed".into());
    }
    Ok(Incident {
        fault,
        readback,
        result,
        concurrent,
        after,
        changed_sha256,
        restored,
    })
}
