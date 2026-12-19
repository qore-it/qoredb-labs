//! Matched two-worker repairs. Only publication granularity differs.
use super::*;
use super::{
    fence::{io, mode},
    overlap::{copy_slots, observed, probe, traffic, witness},
};
use order::sector::volume::{overlap as prior, pair as wire};
use qoredb::quorum::Failure;
use std::{
    sync::{Barrier, mpsc},
    thread,
    time::Duration,
};
use volume::fence::{
    Grant,
    overlap::{Edge, Exchange, Selection, pair::Pair},
};
mod faults;

type Targets = [(usize, usize); 2];
const STEPS: [Targets; 4] = [
    [(0, 1), (1, 2)],
    [(0, 0), (1, 3)],
    [(0, 4), (1, 0)],
    [(0, 2), (1, 0)],
];

fn identity(s: &Exchange, g: &Grant, (i, r): (usize, usize)) -> Result<Option<[u64; 2]>> {
    match s.identity(g, i, r) {
        Ok(id) => Ok(Some(id)),
        Err(Failure::Invalid) => Ok(None),
        Err(e) => Err(format!("holder: {e:?}")),
    }
}

pub(super) fn worker(
    meter: &Meter,
    start: Instant,
    (volume, role): (usize, usize),
    old: Option<[u64; 2]>,
    prepare: impl FnOnce(
        &mut dyn FnMut(Edge) -> bool,
    ) -> std::result::Result<volume::fence::overlap::Bill, Failure>,
) -> Result<wire::Worker> {
    let before = meter.snapshot()?;
    let mut marks = vec![];
    let first = traffic::sample()?;
    let start_ns = ns(start);
    let bill = checked(prepare(&mut |e| {
        marks.push((format!("{e:?}"), ns(start)));
        true
    }))?;
    let ready_ns = ns(start);
    let io = first.until(traffic::sample()?)?;
    let after = meter.snapshot()?;
    Ok(wire::Worker {
        volume,
        role,
        donors: bill.donors,
        old,
        staged: bill.staged,
        pack: bill.pack,
        table: bill.table,
        root: bill.root,
        start_ns,
        marks,
        ready_ns,
        io,
        before,
        after,
    })
}

struct Run<'a> {
    owner: &'a Exchange,
    dir: &'a Path,
    meter: &'a Meter,
    shared: bool,
}

impl Run<'_> {
    fn cut(
        &self,
        pair: &Pair<'_>,
        grant: &Grant,
        targets: Targets,
        mask: u8,
        start: Instant,
        next: &Selection,
    ) -> Result<(Grant, wire::Cut)> {
        let s = self.owner;
        let mut marks = vec![];
        let mut served = None;
        let before = self.meter.snapshot()?;
        let (fresh, retired, start_ns, end_ns, io, held, entry, held_end_ns) =
            thread::scope(|scope| -> Result<_> {
                let (pinned, wait) = mpsc::channel();
                let (release, gate) = mpsc::channel();
                let reader = scope.spawn(move || -> Result<_> {
                    let lease = checked(s.lease(grant))?;
                    pinned.send(()).map_err(|_| "writer gone")?;
                    gate.recv_timeout(Duration::from_secs(30))
                        .map_err(|_| "drain missing")?;
                    let entry = probe(s, grant)?;
                    let held = witness(|k| lease.point(k, 1, Select::Latest, Access::Sector))?;
                    Ok((held, entry, ns(start)))
                });
                wait.recv_timeout(Duration::from_secs(15))
                    .map_err(|_| "pin unavailable")?;
                let initial = traffic::sample()?;
                let start_ns = ns(start);
                let chosen = pair.select(
                    mask,
                    |e| {
                        marks.push((format!("{e:?}"), ns(start)));
                        e != Edge::Draining || release.send(()).is_ok()
                    },
                    |g| {
                        let response = thread::scope(|t| {
                            t.spawn(|| probe(s, g))
                                .join()
                                .map_err(|_| "probe panicked".to_string())
                                .and_then(|p| p)
                        });
                        served = Some((response, ns(start)));
                    },
                );
                let end_ns = ns(start);
                let io = initial.until(traffic::sample()?)?;
                drop(release);
                let outcome = reader.join().map_err(|_| "reader panicked")?;
                let (fresh, retired) = checked(chosen)?;
                let (held, entry, end) = outcome?;
                Ok((fresh, retired, start_ns, end_ns, io, held, entry, end))
            })?;
        let after = self.meter.snapshot()?;
        let (answer, resume_ns) = served.ok_or("missing delivery")?;
        let serving = answer?;
        let stale = probe(s, grant)?;
        let current = probe(s, &fresh)?;
        let installed = [
            identity(s, &fresh, targets[0])?,
            identity(s, &fresh, targets[1])?,
        ];
        let selected_sha256 = observed(self.dir)?;
        if selected_sha256 != sha(&next.page())
            || serving != current
            || entry != stale
            || held.result != current.result
        {
            return Err("inconsistent selection or service".into());
        }
        Ok((
            fresh,
            wire::Cut {
                mask,
                masks: next.masks().try_into().map_err(|_| "mask count")?,
                banks: next.banks().try_into().map_err(|_| "bank count")?,
                selected_sha256,
                installed,
                retired,
                start_ns,
                marks,
                held_end_ns,
                resume_ns,
                end_ns,
                io,
                before,
                after,
                held,
                entry,
                serving,
                stale,
                fresh: current,
            },
        ))
    }

    fn round(
        &self,
        g: &mut Grant,
        selection: &mut Selection,
        targets: Targets,
        reverse: bool,
    ) -> Result<wire::Round> {
        let s = self.owner;
        let old = [identity(s, g, targets[0])?, identity(s, g, targets[1])?];
        let start = Instant::now();
        let pair = checked(s.reserve(g, targets))?;
        let gate = Barrier::new(2);
        let workers = thread::scope(|scope| -> Result<_> {
            let lane = |j: usize| {
                gate.wait();
                worker(self.meter, start, targets[j], old[j], |hook| {
                    pair.prepare(j, hook)
                })
            };
            let a = scope.spawn(move || lane(0));
            let b = lane(1)?;
            Ok([a.join().map_err(|_| "preparer panicked")??, b])
        })?;
        let schedule: &[u8] = if self.shared {
            &[3]
        } else if reverse {
            &[2, 1]
        } else {
            &[1, 2]
        };
        let mut cuts = vec![];
        for &mask in schedule {
            let chosen = targets
                .iter()
                .enumerate()
                .filter_map(|(j, &t)| (mask & (1 << j) != 0).then_some(t))
                .collect::<Vec<_>>();
            *selection = checked(selection.advance(&chosen))?;
            let (fresh, cut) = self.cut(&pair, g, targets, mask, start, selection)?;
            *g = fresh;
            cuts.push(cut);
        }
        drop(pair);
        let total_ns = ns(start);
        if checked(s.collect(g))? != 0 {
            return Err("unpaid retirement".into());
        }
        let mut sweeps = vec![];
        for work in WORK {
            sweeps.push(columns::exercise(self.meter, work, 512, |k, c, t, a| {
                checked(checked(s.lease(g))?.point(k, c, t, a))
            })?);
        }
        Ok(wire::Round {
            workers,
            cuts,
            total_ns,
            sweeps,
        })
    }
}

fn arm(
    dir: &Path,
    src: &Path,
    pin: &PinSet<'_>,
    meter: &Meter,
    shared: bool,
    dense: bool,
) -> Result<wire::Arm> {
    let mut current = checked(pin.first(&[3, 12]))?;
    let mut prior = current.clone();
    for (i, r) in [(0, 1), (1, 2), (0, 0), (1, 3), (0, 4), (1, 0), (1, 0)] {
        prior = checked(prior.next(i, r))?;
    }
    if observed(src)? != sha(&prior.page()) {
        return Err("wrong prior selection".into());
    }
    let cloned = copy_slots(dir, &current, |i, r| {
        src.join(format!("slots/{i}-{r}-{}", (prior.banks()[i] >> r) & 1))
    })?;
    if encode(&meter.device())? != encode(&Meter::discover(&dir.join("slots"))?.device())? {
        return Err("volume device changed".into());
    }
    let (owner, mut g) = checked(pin.paired(dir, &current, true))?;
    let run = Run {
        owner: &owner,
        dir,
        meter,
        shared,
    };
    let mut rounds = vec![];
    for (j, targets) in STEPS.into_iter().enumerate() {
        rounds.push(
            run.round(&mut g, &mut current, targets, j.is_multiple_of(2) == dense)
                .map_err(|e| format!("round {j}: {e}"))?,
        );
    }
    drop(owner);
    let start = Instant::now();
    let (reopened, next) = checked(pin.paired(dir, &current, true))?;
    let restart_ns = ns(start);
    let expired = probe(&reopened, &g)?;
    let restored = probe(&reopened, &next)?;
    drop(reopened);
    let mut incidents = vec![];
    if shared {
        for fault in wire::FAULTS {
            incidents.push(
                faults::challenge(dir, pin, &mut current, fault)
                    .map_err(|e| format!("{fault:?}: {e}"))?,
            );
        }
    }
    Ok(wire::Arm {
        shared,
        cloned,
        rounds,
        expired,
        restored,
        restart_ns,
        incidents,
    })
}

pub(crate) fn run(dir: &Path, pin: &str, out: &Path) -> Result<Value> {
    let binary_sha256 = sha(&io(std::env::current_exe().and_then(fs::read))?);
    let raw = pinned(&dir.join("report.json"), pin, 4 << 20)?;
    let old: prior::Report = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if old.schema != prior::SCHEMA
        || old.qualification != "none"
        || old.profile != order::PROFILE
        || old.histories.iter().map(|h| h.dense).ne([false, true])
    {
        return Err("wrong overlap trial".into());
    }
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if io(parent.canonicalize())?.starts_with(io(dir.canonicalize())?) {
        return Err("nested output".into());
    }
    mkdir(out)?;
    mode(out, 0o700)?;
    let meter = Meter::discover(out)?;
    let mut histories = vec![];
    for h in old.histories {
        let name = if h.dense { "scattered" } else { "sparse" };
        let src = dir.join(name).join("late");
        let dest = out.join(name);
        mkdir(&dest)?;
        mode(&dest, 0o700)?;
        let raw = pinned(
            &src.join("ACTIVE"),
            &h.arms
                .iter()
                .find(|a| !a.early)
                .and_then(|a| a.turns.last())
                .ok_or("missing control")?
                .selected_sha256,
            4096,
        )?;
        let domain = StoreId(
            raw.get(8..24)
                .ok_or("short selector")?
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
        for shared in [!h.dense, h.dense] {
            let label = if shared { "shared" } else { "separate" };
            arms.push(
                arm(&dest.join(label), &src, &selected, &meter, shared, h.dense)
                    .map_err(|e| format!("{name}/{label}: {e}"))?,
            );
        }
        sync(&dest)?;
        histories.push(wire::History {
            dense: h.dense,
            root_sha256: h.root_sha256,
            arms,
        });
    }
    let bytes = encode(&wire::Report {
        schema: wire::SCHEMA.into(),
        qualification: "none".into(),
        profile: order::PROFILE.into(),
        binary_sha256,
        overlap_sha256: pin.into(),
        device: meter.device(),
        histories,
    })?;
    save(&out.join("report.json"), &bytes)?;
    sync(out)?;
    Ok(json!({"schema":wire::SCHEMA,"sha256":sha(&bytes),"qualification":"none","histories":2}))
}
