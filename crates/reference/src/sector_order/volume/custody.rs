//! Rebuild a cold role from live donors, then compare two readback scopes.
use super::fence::{io, mode, prepare, probe};
use super::*;
use order::sector::volume::{custody as data, fence as prior};
use std::{fs::File, io::Write, os::unix::fs::MetadataExt};
use volume::fence::{Grant, Owner, custody::Policy};

mod faults;

pub(super) fn identity(path: &Path) -> Result<[u64; 2]> {
    let m = io(path.symlink_metadata())?;
    if !m.is_file() || m.mode() & 0o222 != 0 || m.nlink() != 1 {
        return Err("invalid immutable candidate".into());
    }
    Ok([m.dev(), m.ino()])
}

fn stage(path: &Path, bytes: &[u8]) -> Result<[u64; 2]> {
    let mut f = io(File::create_new(path))?;
    io(f.write_all(bytes))?;
    mode(path, 0o400)?;
    io(f.sync_all())?;
    drop(f);
    sync(path.parent().ok_or("missing stage directory")?)?;
    identity(path)
}

fn publish(path: &Path, target: &Path) -> Result<()> {
    io(fs::rename(path, target))?;
    sync(target.parent().ok_or("missing destination")?)?;
    sync(path.parent().ok_or("missing source")?)
}

fn timed<T>(meter: &Meter, op: impl FnOnce() -> Result<T>) -> Result<(T, data::Window)> {
    let before = meter.snapshot()?;
    let start = Instant::now();
    let result = op()?;
    let elapsed_ns = ns(start);
    Ok((
        result,
        data::Window {
            before,
            after: meter.snapshot()?,
            elapsed_ns,
        },
    ))
}

fn refused(owner: &Owner, grant: &Grant) -> Result<prior::Probe> {
    let p = probe(owner, grant)?;
    if matches!(p, prior::Probe::Refusal(..)) {
        Ok(p)
    } else {
        Err("revoked grant still usable".into())
    }
}

#[derive(Clone, Copy)]
struct Case {
    role: usize,
    volume: usize,
    initial: [u8; 2],
    adaptive: bool,
    full: bool,
}

fn transfer(pin: &PinSet<'_>, root: &Path, meter: &Meter, c: Case) -> Result<data::Transfer> {
    let Case {
        role,
        volume,
        initial,
        adaptive,
        full,
    } = c;
    let file = root.join(format!("{volume}/{role}.pack"));
    let path = root.parent().ok_or("stage parent")?.join("stage");
    let mut selected = initial;
    selected[volume] &= !(1 << role);
    let old = if initial == selected {
        Some(identity(&file)?)
    } else {
        io(fs::remove_file(&file))?;
        sync(file.parent().ok_or("target parent")?)?;
        None
    };
    let (owner, g) = checked(pin.managed(root, &initial, adaptive))?;
    let initial_watches = checked(owner.watches())?;
    let (built, build) = timed(meter, || checked(owner.rebuild(&g, volume, role)))?;
    let donors = built.donors();
    let root_bytes = built.root_bytes();
    let pack_sha256 = sha(built.bytes());
    let stage_bytes = built.bytes().len();
    let start = Instant::now();
    let staged = stage(&path, built.bytes())?;
    let stage_ns = ns(start);
    let before = probe(&owner, &g)?;
    let pause = Instant::now();
    let ticket = checked(owner.isolate(&g, built))?;
    let isolate_ns = ns(pause);
    let start = Instant::now();
    publish(&path, &file)?;
    let rename_ns = ns(start);
    let policy = if full { Policy::Full } else { Policy::Live };
    let (ready, readback) = timed(meter, || checked(owner.readback(ticket, policy)))?;
    let verified = checked(ready.identity())?;
    let read_bytes = ready.read_bytes();
    let paused = refused(&owner, &g)?;
    let (fresh, install) = timed(meter, || checked(owner.install(ready)))?;
    let pause_ns = ns(pause);
    let installed = checked(owner.identity(&fresh, volume, role))?;
    if old == Some(installed)
        || staged != verified
        || installed != verified
        || installed != identity(&file)?
    {
        return Err("readback not transferred".into());
    }
    let watches = [initial_watches, checked(owner.watches())?];
    let stale = refused(&owner, &g)?;
    let current = probe(&owner, &fresh)?;
    let mut sweeps = vec![];
    for work in WORK {
        sweeps.push(columns::exercise(meter, work, 512, |k, c, t, a| {
            checked(owner.point(&fresh, k, c, t, a))
        })?);
    }
    drop(owner);
    let start = Instant::now();
    let (restart, next) = checked(pin.managed(root, &selected, adaptive))?;
    let restart_ns = ns(start);
    let expired = refused(&restart, &fresh)?;
    let restored = probe(&restart, &next)?;
    if before != current || restored != current || !matches!(current, prior::Probe::Answers(_)) {
        return Err("handoff changed answers".into());
    }
    Ok(data::Transfer {
        full,
        adaptive,
        volume,
        role,
        initial,
        selected,
        donors,
        old,
        staged,
        verified,
        installed,
        pack_sha256,
        stage_bytes,
        root_bytes,
        read_bytes,
        build,
        stage_ns,
        isolate_ns,
        rename_ns,
        readback,
        install,
        pause_ns,
        watches,
        before,
        paused,
        stale,
        current,
        sweeps,
        restart_ns,
        expired,
        restored,
    })
}

fn history(src: &Path, root: &Path, meter: &Meter, h: &prior::History) -> Result<data::History> {
    let (_, cloned) = prepare(src, root)?;
    for i in ["0", "1"] {
        if encode(&Meter::discover(&root.join(i))?.device())? != encode(&meter.device())? {
            return Err("changed volume device".into());
        }
    }
    let head = io(fs::read(root.join("0/0.root")))?;
    let domain = StoreId(
        head.get(16..32)
            .ok_or("short header")?
            .try_into()
            .map_err(|_| "domain")?,
    );
    let pin = PinSet {
        domain,
        epoch: EPOCH,
        generations: GROUP,
        root_sha256: &h.root_sha256,
    };
    let mut transfers = vec![];
    for (role, initial) in [[0, 0], [2, 0], [3, 12], [3, 12], [0, 0]]
        .into_iter()
        .enumerate()
    {
        let first = role.is_multiple_of(2) != h.dense;
        for full in [first, !first] {
            let c = Case {
                role,
                volume: usize::from(role >= 2),
                initial,
                adaptive: role.is_multiple_of(2),
                full,
            };
            transfers.push(
                transfer(&pin, root, meter, c)
                    .map_err(|e| format!("role {role}, full={full}: {e}"))?,
            );
        }
    }
    let mut incidents = vec![];
    for fault in data::FAULTS {
        incidents
            .push(faults::challenge(root, &pin, fault).map_err(|e| format!("{fault:?}: {e}"))?);
    }
    Ok(data::History {
        dense: h.dense,
        root_sha256: h.root_sha256.clone(),
        cloned,
        transfers,
        incidents,
    })
}

pub(crate) fn run(dir: &Path, pin: &str, root: &Path) -> Result<Value> {
    let raw = pinned(&dir.join("report.json"), pin, 4 << 20)?;
    let r: prior::Report = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if r.schema != prior::SCHEMA
        || r.qualification != "none"
        || r.profile != order::PROFILE
        || r.histories.iter().map(|h| h.dense).ne([false, true])
    {
        return Err("wrong fence trial".into());
    }
    let parent = root
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if io(parent.canonicalize())?.starts_with(io(dir.canonicalize())?) {
        return Err("nested destination".into());
    }
    mkdir(root)?;
    mode(root, 0o700)?;
    let meter = Meter::discover(root)?;
    let mut histories = vec![];
    for h in &r.histories {
        let name = if h.dense { "scattered" } else { "sparse" };
        histories.push(
            history(&dir.join(name), &root.join(name), &meter, h)
                .map_err(|e| format!("{name}: {e}"))?,
        );
    }
    let report = data::Report {
        schema: data::SCHEMA.into(),
        profile: order::PROFILE.into(),
        qualification: "none".into(),
        binary_sha256: sha(&io(std::env::current_exe().and_then(fs::read))?),
        fence_sha256: pin.into(),
        device: meter.device(),
        histories,
    };
    let bytes = encode(&report)?;
    save(&root.join("report.json"), &bytes)?;
    sync(root)?;
    Ok(
        json!({"schema":data::SCHEMA,"sha256":sha(&bytes),"qualification":"none","histories":report.histories.len()}),
    )
}
