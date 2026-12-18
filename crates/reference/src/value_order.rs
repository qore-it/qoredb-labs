//! One growing history per input shape. Compare physical representations of identical decisions.
mod replacement;
pub(crate) mod scan;
pub(crate) mod source;

use crate::{Result, encode, file_order::pinned, mkdir, ns, save, sha};
use qoredb::quorum::indexed::generation::{Archive, Bundle, Layout as Mode, Probe, Series};
use qoredb_goals::order::{
    self, mount,
    value::{self, Arm, Bill, Case, History, Layout, Report, Sweep},
    wave::{SHAPES, Shape},
};
use qoredb_reference::checked;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    path::Path,
    time::Instant,
};

fn io<T>(r: std::io::Result<T>) -> Result<T> {
    r.map_err(|e| e.to_string())
}
fn sync(path: &Path) -> Result<()> {
    io(File::open(path).and_then(|d| d.sync_all()))
}

fn sweep(a: &Archive, probe: Probe) -> Result<Sweep> {
    let start = Instant::now();
    let round = checked(a.probe(probe))?;
    let read_ns = ns(start);
    let values_sha256 = sha(&encode(&json!(round.documents))?);
    let start = Instant::now();
    let w = checked(round.finish())?;
    let scrub_ns = ns(start);
    let bill = Bill {
        requests: w.requests,
        physical: w.physical,
        roles: w.roles,
        credited: w.credited,
        scrubbed: w.scrubbed,
        unavailable: w.unavailable,
    };
    Ok(Sweep {
        bill,
        values_sha256,
        read_ns,
        scrub_ns,
    })
}

fn measure(dir: &Path, b: &Bundle) -> Result<(Case, Archive)> {
    let start = Instant::now();
    mkdir(dir)?;
    for (i, p) in b.packs.iter().enumerate() {
        save(&dir.join(format!("{i}.pack")), p)?;
    }
    sync(dir)?;
    for i in 0..3 {
        save(&dir.join(format!("{i}.root")), &b.root)?;
    }
    sync(dir)?;
    sync(dir.parent().ok_or("missing parent")?)?;
    let install_ns = ns(start);
    let start = Instant::now();
    let (live, raw) = checked(Archive::open(dir, &b.seal, 0))?;
    let ready_ns = ns(start);
    let rows_sha256 = sha(&raw);
    let mut sweeps = vec![];
    for mode in [
        Probe::Transcript,
        Probe::Direct,
        Probe::Ordered8,
        Probe::Concentrated,
    ] {
        sweeps.push(sweep(&live, mode)?);
    }
    drop(live);
    let start = Instant::now();
    let (recovered, restored) = checked(Archive::open(dir, &b.seal, 3))?;
    let recovered_ns = ns(start);
    let restored_sha256 = sha(&restored);
    sweeps.push(sweep(&recovered, Probe::Direct)?);
    if raw != restored
        || [1, 2, 4]
            .iter()
            .any(|&i| sweeps[i].values_sha256 != sweeps[0].values_sha256)
    {
        return Err("different replay, direct or reconstructed values".into());
    }
    Ok((
        Case {
            install_ns,
            ready_ns,
            recovered_ns,
            rows_sha256,
            restored_sha256,
            root_sha256: sha(&b.root),
            sweeps,
        },
        recovered,
    ))
}

fn arm(
    dir: &Path,
    series: &Series,
    layout: Layout,
    cohorts: usize,
    k: usize,
    width: usize,
) -> Result<Arm> {
    let target = dir.join(format!("{layout:?}-{cohorts}-{k}"));
    mkdir(&target)?;
    let mode = match layout {
        Layout::Dense => Mode::Dense,
        Layout::Aligned => Mode::Aligned,
        Layout::Slack => Mode::Slack,
    };
    let start = Instant::now();
    let bundles = checked(series.pack(mode, k, value::EPOCH, cohorts * width))?;
    let build_ns = ns(start);
    let mut cases = vec![];
    let mut repaired = None;
    for (n, b) in bundles.iter().enumerate() {
        let path = target.join(n.to_string());
        let (case, archive) = measure(&path, b)?;
        if n == 0 {
            repaired = Some(replacement::patch(&target, b, &archive)?);
        }
        cases.push(case);
    }
    Ok(Arm {
        layout,
        cohorts,
        k,
        build_ns,
        cases,
        replacement: repaired.ok_or("no generation")?,
    })
}

fn history(root: &Path, shape: Shape) -> Result<History> {
    let dir = root.join(format!("{shape:?}"));
    mkdir(&dir)?;
    let (series, source) = source::generate(&dir.join("quorum"), shape)?;
    save(&dir.join("source.json"), &checked(series.canonical())?)?;
    let width = if shape == Shape::Abandon { 8 } else { 24 };
    let mut layouts = vec![];
    for cohorts in value::WIDTHS {
        for k in [2, 3] {
            for layout in value::LAYOUTS {
                layouts.push(arm(&dir, &series, layout, cohorts, k, width)?);
            }
        }
    }
    Ok(History {
        shape,
        source,
        layouts,
    })
}

pub fn run(prior: &Path, pin: &str, root: &Path) -> Result<Value> {
    let raw = pinned(&prior.join("report.json"), pin, 4 << 20)?;
    let control: mount::Report = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if control.schema != mount::SCHEMA
        || control.qualification != "none"
        || control.profile != order::PROFILE
        || control.layouts.len() != 16
    {
        return Err("wrong prior trial".into());
    }
    mkdir(root)?;
    let histories = SHAPES
        .into_iter()
        .map(|s| history(root, s).map_err(|e| format!("{s:?}: {e}")))
        .collect::<Result<_>>()?;
    let report = Report {
        schema: value::SCHEMA.into(),
        qualification: "none".into(),
        profile: order::PROFILE.into(),
        binary_sha256: sha(&io(std::env::current_exe().and_then(fs::read))?),
        mount_sha256: pin.into(),
        histories,
    };
    let raw = encode(&report)?;
    save(&root.join("report.json"), &raw)?;
    sync(root)?;
    Ok(
        json!({"schema":value::SCHEMA,"qualification":"none","sha256":sha(&raw),"histories":report.histories.len()}),
    )
}
