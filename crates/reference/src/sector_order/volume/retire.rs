//! Shared two-role selections with the same cleanup inline or on a bounded worker.
use super::*;
use super::{
    fence::{io, mode},
    overlap::{copy_slots, observed, traffic, witness},
    pair::worker,
};
use order::sector::volume::{overlap::Witness, pair as prior, retire as wire};
use qoredb::quorum::Failure;
use std::{
    sync::{Barrier, mpsc},
    thread,
    time::Duration,
};
use volume::fence::{
    Grant,
    overlap::{
        Edge, Selection,
        retire::{Phase, Station, Ticket, Work},
    },
};

mod faults;
pub(super) mod measure;

type Targets = [(usize, usize); 2];
const A: Targets = [(0, 0), (1, 3)];
const B: Targets = [(0, 1), (1, 2)];
const C: Targets = [(0, 4), (1, 0)];

pub(super) fn probe(s: &Station, g: &Grant) -> Result<Witness> {
    witness(|k| s.lease(g)?.point(k, 1, Select::Latest, Access::Sector))
}

pub(super) fn identity(s: &Station, g: &Grant, t: Targets) -> Result<[[u64; 2]; 2]> {
    let get = |(i, r)| checked(s.identity(g, i, r));
    Ok([get(t[0])?, get(t[1])?])
}

pub(super) fn refusal<T>(v: std::result::Result<T, Failure>) -> Result<String> {
    v.err()
        .map(|e| format!("{e:?}"))
        .ok_or("unexpected acceptance".into())
}

fn arm(dir: &Path, src: &Path, pin: &PinSet<'_>, meter: &Meter, queued: bool) -> Result<wire::Arm> {
    let mut from = checked(pin.first(&[3, 12]))?;
    for (i, r) in [
        (0, 1),
        (1, 2),
        (0, 0),
        (1, 3),
        (0, 4),
        (1, 0),
        (0, 2),
        (1, 0),
    ] {
        from = checked(from.next(i, r))?;
    }
    if observed(src)? != sha(&from.page()) {
        return Err("unexpected separate selection".into());
    }
    let mut current = checked(pin.first(&[0, 0]))?;
    let cloned = copy_slots(dir, &current, |i, r| {
        src.join(format!("slots/{i}-{r}-{}", (from.banks()[i] >> r) & 1))
    })?;
    if encode(&Meter::discover(&dir.join("slots"))?.device())? != encode(&meter.device())? {
        return Err("different slot device".into());
    }
    let (s, mut g) = checked(pin.retiring(dir, &current))?;
    let run = measure::Run {
        dir,
        owner: &s,
        meter,
        queued,
    };
    let mut windows = vec![];
    for targets in [[A, B], [C, A], [B, C]] {
        windows.push(run.window(targets, &mut current, &mut g)?);
    }
    drop(s);
    let start = Instant::now();
    let (s, fresh) = checked(pin.retiring(dir, &current))?;
    let restart_ns = ns(start);
    let expired = probe(&s, &g)?;
    let restored = probe(&s, &fresh)?;
    if checked(s.recover(&fresh))? != 0 {
        return Err("unexpected cleanup after drain".into());
    }
    drop(s);
    let mut incidents = vec![];
    if queued {
        for fault in wire::FAULTS {
            incidents.push(
                faults::challenge(dir, pin, &mut current, fault)
                    .map_err(|e| format!("{fault:?}: {e}"))?,
            );
        }
    }
    Ok(wire::Arm {
        queued,
        cloned,
        windows,
        restart_ns,
        expired,
        restored,
        incidents,
    })
}

pub(crate) fn run(input: &Path, pin: &str, out: &Path) -> Result<Value> {
    let binary_sha256 = sha(&io(std::env::current_exe().and_then(fs::read))?);
    let raw = pinned(&input.join("report.json"), pin, 4 << 20)?;
    let old: prior::Report = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if old.schema != prior::SCHEMA
        || old.qualification != "none"
        || old.profile != order::PROFILE
        || old.histories.iter().map(|h| h.dense).ne([false, true])
    {
        return Err("wrong pair trial".into());
    }
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if io(parent.canonicalize())?.starts_with(io(input.canonicalize())?) {
        return Err("nested destination".into());
    }
    mkdir(out)?;
    mode(out, 0o700)?;
    let meter = Meter::discover(out)?;
    let mut histories = vec![];
    for h in old.histories {
        let name = if h.dense { "scattered" } else { "sparse" };
        let src = input.join(name).join("separate");
        let last = h
            .arms
            .iter()
            .find(|a| !a.shared)
            .and_then(|a| a.rounds.last())
            .and_then(|r| r.cuts.last())
            .ok_or("missing control")?;
        let active = pinned(&src.join("ACTIVE"), &last.selected_sha256, 4096)?;
        let domain = StoreId(
            active
                .get(8..24)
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
        let dest = out.join(name);
        mkdir(&dest)?;
        mode(&dest, 0o700)?;
        let mut arms = vec![];
        for queued in [h.dense, !h.dense] {
            let label = if queued { "queued" } else { "inline" };
            arms.push(
                arm(&dest.join(label), &src, &selected, &meter, queued)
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
        profile: order::PROFILE.into(),
        qualification: "none".into(),
        binary_sha256,
        pair_sha256: pin.into(),
        device: meter.device(),
        histories,
    })?;
    save(&out.join("report.json"), &bytes)?;
    sync(out)?;
    Ok(json!({"schema":wire::SCHEMA,"qualification":"none","sha256":sha(&bytes),"histories":2}))
}
