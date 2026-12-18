//! D057: move the same protected readback across the reader drain.
use super::fence::{duplicate, io, mode};
use super::*;
use order::sector::volume::{custody as prior, fence::Probe, overlap as data};
use qoredb::quorum::Failure;
use std::{sync::mpsc, thread, time::Duration};
use volume::fence::{
    Grant,
    overlap::{Edge, Exchange, Schedule, Selection},
};
mod faults;
pub(super) mod traffic;

pub(super) fn witness(
    read: impl Fn(u8) -> std::result::Result<volume::Routed, Failure>,
) -> Result<data::Witness> {
    let mut roles = [0; 5];
    let mut keys = 0;
    let result = match (read(99), read(0)) {
        (Ok(a), Ok(b)) => {
            let (a, b) = (a.selection, b.selection);
            if a.document.is_some() || b.document.is_none() {
                return Err("wrong cut-one witness".into());
            }
            for (j, r) in roles.iter_mut().enumerate() {
                *r = a.data[j] + b.data[j];
            }
            keys = a.key_reads + b.key_reads;
            Probe::Answers(sha(&encode(&json!([a.document, b.document]))?))
        }
        (Err(a), Err(b)) => Probe::Refusal(format!("{a:?}"), format!("{b:?}")),
        _ => return Err("partial access during handoff".into()),
    };
    Ok(data::Witness {
        result,
        roles,
        keys,
    })
}

pub(super) fn probe(s: &Exchange, g: &Grant) -> Result<data::Witness> {
    witness(|k| s.lease(g)?.point(k, 1, Select::Latest, Access::Sector))
}

pub(super) fn observed(dir: &Path) -> Result<String> {
    Ok(sha(&io(fs::read(dir.join("ACTIVE")))?))
}

fn prepare(src: &Path, dir: &Path, first: &Selection) -> Result<usize> {
    copy_slots(dir, first, |i, _| src.join(i.to_string()))
}

pub(super) fn copy_slots(
    dir: &Path,
    first: &Selection,
    at: impl Fn(usize, usize) -> std::path::PathBuf,
) -> Result<usize> {
    let slots = dir.join("slots");
    mkdir(dir)?;
    mode(dir, 0o700)?;
    mkdir(&slots)?;
    mode(&slots, 0o700)?;
    let mut cloned = 0;
    for (i, m) in first.masks().iter().enumerate() {
        for r in 0..5 {
            for bank in 0..2 {
                let d = slots.join(format!("{i}-{r}-{bank}"));
                mkdir(&d)?;
                mode(&d, 0o700)?;
                if bank != 0 || m & (1 << r) != 0 {
                    continue;
                }
                let source = at(i, r);
                if !io(source.symlink_metadata())?.is_dir() {
                    return Err("wrong custody volume".into());
                }
                for suffix in ["pack", "keys", "root"] {
                    if r > 2 && suffix != "pack" {
                        continue;
                    }
                    let name = format!("{r}.{suffix}");
                    cloned += usize::from(duplicate(&source.join(&name), &d.join(&name))?);
                }
                sync(&d)?;
            }
        }
    }
    sync(&slots)?;
    let path = dir.join("ACTIVE");
    save(&path, &first.page())?;
    mode(&path, 0o400)?;
    io(io(fs::File::open(path))?.sync_all())?;
    sync(dir)?;
    Ok(cloned)
}

struct Trial<'a> {
    dir: &'a Path,
    meter: &'a Meter,
    owner: &'a Exchange,
    early: bool,
}

impl Trial<'_> {
    fn turn(
        &self,
        g: &Grant,
        next: &Selection,
        volume: usize,
        role: usize,
    ) -> Result<(Grant, data::Turn)> {
        let s = self.owner;
        let old = match s.identity(g, volume, role) {
            Ok(v) => Some(v),
            Err(Failure::Invalid) => None,
            Err(e) => return Err(format!("old holder: {e:?}")),
        };
        let policy = if self.early {
            Schedule::Early
        } else {
            Schedule::Late
        };
        let mut marks = vec![];
        let mut during = None;
        let mut resumed = None;
        let mut drain = None;
        let before = self.meter.snapshot()?;
        let (
            (new, bill),
            total_ns,
            after,
            held,
            entry,
            held_end_ns,
            io_before_drain,
            io_after_drain,
        ) = thread::scope(|scope| -> Result<_> {
            let (armed, wait) = mpsc::channel();
            let (release, requested) = mpsc::channel::<Instant>();
            let reader = scope.spawn(move || -> Result<_> {
                let pin = checked(s.lease(g))?;
                armed.send(()).map_err(|_| "no writer")?;
                let start = requested
                    .recv_timeout(Duration::from_secs(60))
                    .map_err(|_| "no drain")?;
                let entry = probe(s, g)?;
                let held = witness(|k| pin.point(k, 1, Select::Latest, Access::Sector))?;
                Ok((held, entry, ns(start)))
            });
            wait.recv_timeout(Duration::from_secs(15))
                .map_err(|_| "reader unavailable")?;
            let first = traffic::sample()?;
            let mut split = None;
            let start = Instant::now();
            let result = s.publish(
                g,
                volume,
                role,
                policy,
                |e| {
                    marks.push((format!("{e:?}"), ns(start)));
                    match e {
                        Edge::Draining => {
                            let prior = traffic::sample();
                            drain = Some(self.meter.snapshot());
                            split = Some((prior, traffic::sample()));
                            return release.send(start).is_ok();
                        }
                        Edge::Reading => {
                            during = Some(thread::scope(|t| {
                                t.spawn(|| probe(s, g))
                                    .join()
                                    .map_err(|_| "probe panicked".to_string())
                                    .and_then(|p| p)
                            }));
                        }
                        _ => {}
                    }
                    true
                },
                |fresh| {
                    let answer = thread::scope(|t| {
                        t.spawn(|| probe(s, fresh))
                            .join()
                            .map_err(|_| "serving probe panicked".to_string())
                            .and_then(|p| p)
                    });
                    resumed = Some((answer, ns(start)));
                },
            );
            let total_ns = ns(start);
            drop(release);
            let end = traffic::sample()?;
            let (a, b) = split.take().ok_or("no drain counters")?;
            let after = self.meter.snapshot()?;
            let outcome = reader.join().map_err(|_| "reader panicked")?;
            let result = checked(result)?;
            let (held, entry, held_done) = outcome?;
            Ok((
                result,
                total_ns,
                after,
                held,
                entry,
                held_done,
                first.until(a?)?,
                b?.until(end)?,
            ))
        })?;
        let during = during.ok_or("missing readback")??;
        let drain = drain.ok_or("missing withdrawal")??;
        let installed = checked(s.identity(&new, volume, role))?;
        let selected_sha256 = observed(self.dir)?;
        let stale = probe(s, g)?;
        let fresh = probe(s, &new)?;
        let (answer, resume_ns) = resumed.ok_or("grant not dispatched")?;
        let serving = answer?;
        if bill.staged != installed
            || selected_sha256 != sha(&next.page())
            || held.result != fresh.result
            || !matches!(fresh.result, Probe::Answers(_))
            || entry.result != stale.result
            || serving != fresh
            || !matches!(stale.result, Probe::Refusal(..))
            || &during != (if self.early { &held } else { &entry })
        {
            return Err("incorrect standby transition".into());
        }
        let mut sweeps = vec![];
        for work in WORK {
            sweeps.push(columns::exercise(self.meter, work, 512, |k, c, t, a| {
                checked(checked(s.lease(&new))?.point(k, c, t, a))
            })?);
        }
        Ok((
            new,
            data::Turn {
                volume,
                role,
                masks: next.masks().try_into().map_err(|_| "volume count")?,
                banks: next.banks().try_into().map_err(|_| "bank count")?,
                selected_sha256,
                donors: bill.donors,
                pack: bill.pack,
                root: bill.root,
                table: bill.table,
                retired: bill.retired,
                old,
                staged: bill.staged,
                installed,
                marks,
                held_end_ns,
                resume_ns,
                total_ns,
                held,
                entry,
                during,
                serving,
                stale,
                fresh,
                io_before_drain,
                io_after_drain,
                before,
                drain,
                after,
                sweeps,
            },
        ))
    }
}

fn arm(src: &Path, dir: &Path, pin: &PinSet<'_>, meter: &Meter, early: bool) -> Result<data::Arm> {
    let mut current = checked(pin.first(&[3, 12]))?;
    let cloned = prepare(src, dir, &current)?;
    if encode(&Meter::discover(&dir.join("slots"))?.device())? != encode(&meter.device())? {
        return Err("volume device changed".into());
    }
    let (owner, mut grant) = checked(pin.exchange(dir, &current, true))?;
    let t = Trial {
        dir,
        meter,
        owner: &owner,
        early,
    };
    let mut turns = vec![];
    for (i, r) in [(0, 1), (1, 2), (0, 0), (1, 3), (0, 4), (1, 0), (1, 0)] {
        current = checked(current.next(i, r))?;
        let (fresh, turn) = t
            .turn(&grant, &current, i, r)
            .map_err(|e| format!("turn {}: {e}", current.turn()))?;
        turns.push(turn);
        grant = fresh;
    }
    drop(owner);
    let start = Instant::now();
    let (next, g) = checked(pin.exchange(dir, &current, true))?;
    let restart_ns = ns(start);
    let expired = probe(&next, &grant)?;
    let restored = probe(&next, &g)?;
    if checked(next.collect(&g))? != 0 {
        return Err("unretired file".into());
    }
    drop(next);
    let mut incidents = vec![];
    if early {
        for fault in data::FAULTS {
            incidents.push(
                faults::challenge(dir, pin, &mut current, fault)
                    .map_err(|e| format!("{fault:?}: {e}"))?,
            );
        }
    }
    Ok(data::Arm {
        early,
        cloned,
        turns,
        restart_ns,
        expired,
        restored,
        incidents,
    })
}

pub(crate) fn run(input: &Path, pin: &str, out: &Path) -> Result<Value> {
    let binary_sha256 = sha(&io(std::env::current_exe().and_then(fs::read))?);
    let bytes = pinned(&input.join("report.json"), pin, 4 << 20)?;
    let old: prior::Report = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if old.schema != prior::SCHEMA
        || old.profile != order::PROFILE
        || old.qualification != "none"
        || old.histories.iter().map(|h| h.dense).ne([false, true])
    {
        return Err("wrong custody trial".into());
    }
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if io(parent.canonicalize())?.starts_with(io(input.canonicalize())?) {
        return Err("nested output".into());
    }
    mkdir(out)?;
    mode(out, 0o700)?;
    let meter = Meter::discover(out)?;
    let mut histories = vec![];
    for h in old.histories {
        let name = if h.dense { "scattered" } else { "sparse" };
        let src = input.join(name);
        let dir = out.join(name);
        mkdir(&dir)?;
        mode(&dir, 0o700)?;
        let head = io(fs::read(src.join("0/0.root")))?;
        let domain = StoreId(
            head.get(16..32)
                .ok_or("short root")?
                .try_into()
                .map_err(|_| "domain")?,
        );
        let selected = PinSet {
            domain,
            epoch: EPOCH,
            generations: GROUP,
            root_sha256: &h.root_sha256,
        };
        let mut arms = vec![];
        for early in [h.dense, !h.dense] {
            let id = if early { "early" } else { "late" };
            arms.push(
                arm(&src, &dir.join(id), &selected, &meter, early)
                    .map_err(|e| format!("{name}/{id}: {e}"))?,
            );
        }
        sync(&dir)?;
        histories.push(data::History {
            dense: h.dense,
            root_sha256: h.root_sha256,
            arms,
        });
    }
    let r = data::Report {
        schema: data::SCHEMA.into(),
        profile: order::PROFILE.into(),
        qualification: "none".into(),
        binary_sha256,
        custody_sha256: pin.into(),
        device: meter.device(),
        histories,
    };
    let bytes = encode(&r)?;
    save(&out.join("report.json"), &bytes)?;
    sync(out)?;
    Ok(
        json!({"schema":data::SCHEMA,"sha256":sha(&bytes),"qualification":"none","histories":r.histories.len()}),
    )
}
