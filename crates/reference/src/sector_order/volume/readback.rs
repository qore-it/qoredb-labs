//! Interleave a ready selection with another volume's physical readback.
use super::fence::{io, mode};
use super::overlap::{copy_slots, observed, traffic, witness};
use super::retire::{identity, probe, refusal};
use super::*;
use order::sector::volume::{admit as prior, readback as wire};
use volume::fence::{
    Grant,
    overlap::{
        Edge, Selection,
        pair::ReadLease,
        retire::{Admission, Station, Ticket},
    },
};
use wire::ArmKind::{self, *};

mod faults;
mod measure;

type Targets = [(usize, usize); 2];
const STEPS: [Targets; 4] = [
    [(0, 0), (1, 3)],
    [(0, 1), (1, 2)],
    [(0, 4), (1, 0)],
    [(0, 2), (1, 4)],
];

fn arm(
    root: &Path,
    source: &Path,
    from: &Selection,
    pin: &PinSet<'_>,
    meter: &Meter,
    kind: ArmKind,
) -> Result<wire::Arm> {
    let dir = root.join(format!("{kind:?}").to_ascii_lowercase());
    let mut cut = checked(pin.first(&[0, 0]))?;
    let cloned = copy_slots(&dir, &cut, |i, r| {
        source.join(format!("slots/{i}-{r}-{}", (from.banks()[i] >> r) & 1))
    })?;
    if encode(&Meter::discover(&dir.join("slots"))?.device())? != encode(&meter.device())? {
        return Err("readback device changed".into());
    }
    let (s, mut g) = checked(pin.admitting(&dir, &cut, Admission::Pool))?;
    let mut rounds = vec![];
    for (i, targets) in STEPS
        .into_iter()
        .chain((kind != Wave).then_some(STEPS[0]))
        .enumerate()
    {
        let run = measure::Run {
            dir: &dir,
            s: &s,
            meter,
            kind,
            targets,
            start: Instant::now(),
        };
        rounds.push(
            run.round(&mut g, &mut cut, i == STEPS.len())
                .map_err(|e| format!("turn {i}: {e}"))?,
        );
    }
    drop(s);
    let mut incidents = vec![];
    if kind == Pinned {
        for fault in wire::FAULTS {
            incidents.push(
                faults::challenge(&dir, pin, &mut cut, fault)
                    .map_err(|e| format!("{fault:?}: {e}"))?,
            );
        }
    }
    let (s, fresh) = checked(pin.admitting(&dir, &cut, Admission::Pool))?;
    let expired = probe(&s, &g)?;
    let restored = probe(&s, &fresh)?;
    if checked(s.recover(&fresh))? != 0 {
        return Err("unpaid readback debt".into());
    }
    let mut sweeps = vec![];
    for work in WORK {
        sweeps.push(columns::exercise(meter, work, 512, |k, c, t, a| {
            checked(checked(s.lease(&fresh))?.point(k, c, t, a))
        })?);
    }
    sync(&dir)?;
    Ok(wire::Arm {
        kind,
        cloned,
        rounds,
        incidents,
        expired,
        restored,
        sweeps,
    })
}

fn history(input: &Path, out: &Path, h: prior::History, meter: &Meter) -> Result<wire::History> {
    let name = if h.dense { "scattered" } else { "sparse" };
    let src = input.join(name).join("combined");
    let episode = h
        .arms
        .iter()
        .find(|a| a.policy == "Combined")
        .and_then(|a| a.episodes.first())
        .ok_or("missing combined control")?;
    let active = pinned(&src.join("ACTIVE"), &episode.selected, 4096)?;
    let pin = PinSet {
        domain: StoreId(
            active
                .get(8..24)
                .ok_or("short cut")?
                .try_into()
                .map_err(|_| "domain")?,
        ),
        epoch: EPOCH,
        generations: GROUP,
        root_sha256: &h.root_sha256,
    };
    let mut from = checked(pin.first(&[0, 0]))?;
    for t in &STEPS[..2] {
        from = checked(from.advance(t))?;
    }
    if from.page().as_slice() != active {
        return Err("wrong control marker".into());
    }
    let dir = out.join(name);
    mkdir(&dir)?;
    mode(&dir, 0o700)?;
    let mut arms = vec![];
    for kind in if h.dense {
        [Wave, Pinned, Held]
    } else {
        [Held, Pinned, Wave]
    } {
        arms.push(
            arm(&dir, &src, &from, &pin, meter, kind)
                .map_err(|e| format!("{name}/{kind:?}: {e}"))?,
        );
    }
    sync(&dir)?;
    Ok(wire::History {
        dense: h.dense,
        root_sha256: h.root_sha256,
        arms,
    })
}

pub(crate) fn run(input: &Path, pin: &str, out: &Path) -> Result<Value> {
    let raw = pinned(&input.join("report.json"), pin, 4 << 20)?;
    let old: prior::Report = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if old.schema != prior::SCHEMA
        || old.qualification != "none"
        || old.profile != order::PROFILE
        || old.histories.iter().map(|h| h.dense).ne([false, true])
    {
        return Err("wrong admission trial".into());
    }
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if io(parent.canonicalize())?.starts_with(io(input.canonicalize())?) {
        return Err("nested destination".into());
    }
    let binary_sha256 = sha(&io(std::env::current_exe().and_then(fs::read))?);
    mkdir(out)?;
    mode(out, 0o700)?;
    let meter = Meter::discover(out)?;
    let histories = old
        .histories
        .into_iter()
        .map(|h| history(input, out, h, &meter))
        .collect::<Result<Vec<_>>>()?;
    let bytes = encode(&wire::Report {
        schema: wire::SCHEMA.into(),
        profile: order::PROFILE.into(),
        qualification: "none".into(),
        binary_sha256,
        admit_sha256: pin.into(),
        device: meter.device(),
        histories,
    })?;
    save(&out.join("report.json"), &bytes)?;
    sync(out)?;
    Ok(json!({"schema":wire::SCHEMA,"qualification":"none","sha256":sha(&bytes),"histories":2}))
}
