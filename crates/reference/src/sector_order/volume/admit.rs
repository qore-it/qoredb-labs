//! Controlled reservation pressure, not a timed capacity benchmark.
use super::fence::{io, mode};
use super::overlap::{copy_slots, observed, traffic};
use super::retire::{identity, probe, refusal};
use super::*;
use order::sector::volume::{admit as wire, retire as prior};
use volume::fence::{
    Grant,
    overlap::{
        Edge, Selection,
        retire::{Admission, Phase, Station, Ticket, Work},
    },
};
use wire::Case;

mod episode;

type Targets = [(usize, usize); 2];
const A: Targets = [(0, 0), (1, 3)];
const B: Targets = [(0, 1), (1, 2)];
const C: Targets = [(0, 4), (1, 0)];
const D: Targets = [(0, 2), (1, 4)];

fn arm(
    root: &Path,
    src: &Path,
    pin: &PinSet<'_>,
    meter: &Meter,
    policy: Admission,
) -> Result<wire::Arm> {
    let label = format!("{policy:?}");
    let dir = root.join(label.to_ascii_lowercase());
    let mut selected = checked(pin.first(&[0, 0]))?;
    let cloned = copy_slots(&dir, &selected, |i, r| src.join(format!("slots/{i}-{r}-0")))?;
    if encode(&Meter::discover(&dir.join("slots"))?.device())? != encode(&meter.device())? {
        return Err("different admission device".into());
    }
    let cases: &[Case] = match policy {
        Admission::Combined => &[Case::Control],
        _ => &wire::CASES,
    };
    let mut episodes = vec![];
    for &case in cases {
        episodes.push(
            episode::run(&dir, pin, &mut selected, meter, policy, case)
                .map_err(|e| format!("{label}/{case:?}: {e}"))?,
        );
    }
    let (s, g) = checked(pin.admitting(&dir, &selected, policy))?;
    if checked(s.recover(&g))? != 0 {
        return Err("unpaid admission work".into());
    }
    let mut sweeps = vec![];
    for work in WORK {
        sweeps.push(columns::exercise(meter, work, 512, |k, c, t, a| {
            checked(checked(s.lease(&g))?.point(k, c, t, a))
        })?);
    }
    sync(&dir)?;
    Ok(wire::Arm {
        policy: label,
        cloned,
        episodes,
        sweeps,
    })
}

fn history(input: &Path, out: &Path, h: prior::History, meter: &Meter) -> Result<wire::History> {
    let name = if h.dense { "scattered" } else { "sparse" };
    let src = input.join(name).join("inline");
    let end = h
        .arms
        .iter()
        .find(|x| !x.queued)
        .and_then(|a| a.windows.last())
        .and_then(|w| w.events.last())
        .ok_or("missing inline selection")?;
    let marker = pinned(&src.join("ACTIVE"), &end.cut.selected_sha256, 4096)?;
    let pin = PinSet {
        domain: StoreId(
            marker
                .get(8..24)
                .ok_or("short selector")?
                .try_into()
                .map_err(|_| "domain")?,
        ),
        epoch: EPOCH,
        generations: GROUP,
        root_sha256: &h.root_sha256,
    };
    let mut selected = checked(pin.first(&[0, 0]))?;
    for pair in [A, B, C, A, B, C] {
        selected = checked(selected.advance(&pair))?;
    }
    if selected.page().as_slice() != marker {
        return Err("wrong inline cut".into());
    }
    let dest = out.join(name);
    mkdir(&dest)?;
    mode(&dest, 0o700)?;
    let mut arms = vec![];
    for policy in [Admission::Combined, Admission::Split, Admission::Pool] {
        arms.push(arm(&dest, &src, &pin, meter, policy)?);
    }
    sync(&dest)?;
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
        return Err("wrong retirement trial".into());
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
        retire_sha256: pin.into(),
        device: meter.device(),
        histories,
    })?;
    save(&out.join("report.json"), &bytes)?;
    sync(out)?;
    Ok(json!({"schema":wire::SCHEMA,"qualification":"none","sha256":sha(&bytes),"histories":2}))
}
