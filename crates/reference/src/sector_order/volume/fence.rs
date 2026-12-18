//! Paired walks and owner-guarded reads over the same private XFS files.
use super::*;
use order::sector::volume::{columns as control, fence as wire};
use std::{
    fs::File,
    os::unix::fs::{MetadataExt, PermissionsExt},
};
use volume::fence::{Grant, Owner};
mod faults;
pub(super) use faults::probe;

pub(super) fn io<T>(value: std::io::Result<T>) -> Result<T> {
    value.map_err(|e| e.to_string())
}
pub(super) fn mode(p: &Path, permissions: u32) -> Result<()> {
    io(fs::set_permissions(
        p,
        fs::Permissions::from_mode(permissions),
    ))
}

pub(super) fn duplicate(src: &Path, dest: &Path) -> Result<bool> {
    let stat = io(src.symlink_metadata())?;
    if !stat.is_file() || stat.nlink() != 1 || stat.len() == 0 || stat.len() > 8 << 20 {
        return Err("unexpected copy source".into());
    }
    let mut from = io(File::open(src))?;
    let mut to = io(File::create_new(dest))?;
    #[cfg(not(any(target_arch = "sparc", target_arch = "sparc64")))]
    let cloned = match rustix::fs::ioctl_ficlone(&to, &from) {
        Ok(()) => true,
        Err(rustix::io::Errno::NOTTY | rustix::io::Errno::OPNOTSUPP | rustix::io::Errno::XDEV) => {
            false
        }
        Err(e) => return Err(e.to_string()),
    };
    #[cfg(any(target_arch = "sparc", target_arch = "sparc64"))]
    let cloned = false;
    if !cloned && io(std::io::copy(&mut from, &mut to))? != stat.len() {
        return Err("short copy".into());
    }
    mode(dest, 0o400)?;
    io(to.sync_all())?;
    drop(to);
    if io(fs::read(src))? != io(fs::read(dest))? {
        return Err("copy changed".into());
    }
    Ok(cloned)
}

pub(super) fn prepare(src: &Path, dir: &Path) -> Result<(usize, usize)> {
    mkdir(dir)?;
    mode(dir, 0o700)?;
    let (mut copies, mut cloned) = (0, 0);
    for i in ["0", "1"] {
        let origin = src.join(i);
        if !io(origin.symlink_metadata())?.is_dir() {
            return Err("missing volume".into());
        }
        let part = dir.join(i);
        mkdir(&part)?;
        mode(&part, 0o700)?;
        for (suffix, count) in [("pack", 5), ("keys", 3), ("root", 3)] {
            for j in 0..count {
                let name = format!("{j}.{suffix}");
                cloned += usize::from(duplicate(&origin.join(&name), &part.join(&name))?);
                copies += 1;
            }
            sync(&part)?;
        }
    }
    sync(dir)?;
    Ok((copies, cloned))
}

fn limits() -> Result<wire::Limits> {
    let setting = |name: &str| -> Result<u64> {
        io(fs::read_to_string(
            Path::new("/proc/sys/fs/inotify").join(name),
        ))?
        .trim()
        .parse::<u64>()
        .map_err(|e| e.to_string())
    };
    let files = io(fs::read_to_string("/proc/self/limits"))?
        .lines()
        .find_map(|l| l.strip_prefix("Max open files"))
        .and_then(|s| s.split_ascii_whitespace().next())
        .and_then(|s| s.parse().ok())
        .ok_or("missing descriptor limit")?;
    Ok(wire::Limits {
        watches: setting("max_user_watches")?,
        instances: setting("max_user_instances")?,
        queue: setting("max_queued_events")?,
        files,
    })
}

fn measure(
    pin: &PinSet<'_>,
    dir: &Path,
    meter: &Meter,
    dense: bool,
    old: &control::Open,
) -> Result<wire::Open> {
    let (missing, adaptive) = (old.missing, old.adaptive);
    let start = Instant::now();
    let chain = checked(pin.chain(dir, &missing, adaptive))?;
    let walk_ns = ns(start);
    let start = Instant::now();
    let (owner, grant) = checked(pin.managed(dir, &missing, adaptive))?;
    let owner_ns = ns(start);
    let watches = checked(owner.watches())?;
    let mut pairs = vec![];
    if old.sweeps.len() != 6 {
        return Err("missing reference sweep".into());
    }
    for (i, s) in old.sweeps.iter().enumerate() {
        if !matches!(s.width, 512 | 4096) {
            return Err("invalid transfer width".into());
        }
        let full = || {
            columns::exercise(meter, s.work, s.width, |k, c, t, a| {
                checked(chain.point(k, c, t, a))
            })
        };
        let lease = || {
            columns::exercise(meter, s.work, s.width, |k, c, t, a| {
                checked(owner.point(&grant, k, c, t, a))
            })
        };
        let before = checked(owner.observations())?;
        let owner_first = (i + usize::from(dense)).is_multiple_of(2);
        let (walk, fenced) = if owner_first {
            let v = lease()?;
            (full()?, v)
        } else {
            (full()?, lease()?)
        };
        let observations = checked(owner.observations())?
            .checked_sub(before)
            .ok_or("check counter reset")?;
        for v in [&walk, &fenced] {
            if s.answers_sha256 != v.answers_sha256
                || v.charge != s.charge
                || v.prior_probes != s.prior_probes
                || v.prior_winners != s.prior_winners
                || v.cross_links != s.cross_links
            {
                return Err("owner check changed an answer or read".into());
            }
        }
        pairs.push(wire::Pair {
            walk,
            fenced,
            observations,
            owner_first,
        });
    }
    Ok(wire::Open {
        adaptive,
        missing,
        watches,
        walk_ns,
        owner_ns,
        pairs,
    })
}

fn history(src: &Path, dir: &Path, meter: &Meter, old: &control::History) -> Result<wire::History> {
    let start = Instant::now();
    let (copies, cloned) = prepare(src, dir)?;
    let prepare_ns = ns(start);
    for index in ["0", "1"] {
        if encode(&Meter::discover(&dir.join(index))?.device())? != encode(&meter.device())? {
            return Err("changed volume device".into());
        }
    }
    let root = io(fs::read(dir.join("0/0.root")))?;
    let domain = StoreId(
        root.get(16..32)
            .ok_or("short header")?
            .try_into()
            .map_err(|_| "invalid domain")?,
    );
    let pin = PinSet {
        domain,
        epoch: EPOCH,
        generations: GROUP,
        root_sha256: &old.root_sha256,
    };
    if old.opens.len() != 4 {
        return Err("missing controls".into());
    }
    let mut opens = vec![];
    for o in &old.opens {
        opens.push(measure(&pin, dir, meter, old.dense, o)?);
    }
    let mut incidents = vec![];
    for fault in wire::FAULTS {
        incidents.push(faults::challenge(dir, &pin, fault).map_err(|e| format!("{fault:?}: {e}"))?);
    }
    Ok(wire::History {
        dense: old.dense,
        root_sha256: old.root_sha256.clone(),
        copies,
        cloned,
        prepare_ns,
        opens,
        incidents,
    })
}

pub(crate) fn run(prior: &Path, pin: &str, root: &Path) -> Result<Value> {
    let raw = pinned(&prior.join("report.json"), pin, 4 << 20)?;
    let r: control::Report = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if r.schema != control::SCHEMA
        || r.profile != order::PROFILE
        || r.qualification != "none"
        || r.histories.iter().map(|h| h.dense).ne([false, true])
    {
        return Err("wrong column trial".into());
    }
    let parent = root
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if io(parent.canonicalize())?.starts_with(io(prior.canonicalize())?) {
        return Err("destination inside source".into());
    }
    mkdir(root)?;
    mode(root, 0o700)?;
    let limits = limits()?;
    let meter = Meter::discover(root)?;
    let mut histories = vec![];
    for h in &r.histories {
        let name = if h.dense { "scattered" } else { "sparse" };
        histories.push(
            history(&prior.join(name), &root.join(name), &meter, h)
                .map_err(|e| format!("{name}: {e}"))?,
        );
    }
    let r = wire::Report {
        schema: wire::SCHEMA.into(),
        profile: order::PROFILE.into(),
        qualification: "none".into(),
        columns_sha256: pin.into(),
        binary_sha256: sha(&io(std::env::current_exe().and_then(fs::read))?),
        device: meter.device(),
        limits,
        histories,
    };
    let bytes = encode(&r)?;
    save(&root.join("report.json"), &bytes)?;
    sync(root)?;
    Ok(
        json!({"schema":wire::SCHEMA,"qualification":"none","sha256":sha(&bytes),"histories":r.histories.len()}),
    )
}
