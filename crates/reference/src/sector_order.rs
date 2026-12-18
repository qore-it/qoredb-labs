//! Reuse D050 source bytes. Cross read widths on the same immutable files.
mod meter;
pub(crate) mod projection;
pub(crate) mod volume;
use crate::{Result, encode, file_order::pinned, mkdir, ns, save, sha};
use meter::Meter;
use qoredb::{
    StoreId, VersionId,
    handoff::branches::Select,
    quorum::indexed::generation::sector::{self, Access, Choice, Reader},
};
use qoredb_goals::order::{
    self,
    sector::*,
    value,
    wave::{SHAPES, Shape},
};
use qoredb_reference::checked;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    path::Path,
    time::Instant,
};

fn sync(path: &Path) -> Result<()> {
    File::open(path)
        .and_then(|d| d.sync_all())
        .map_err(|e| e.to_string())
}

fn queries(raw: &[u8]) -> Result<Vec<(VersionId, u8)>> {
    let rows: Vec<(Value, Value)> = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
    let mut queries = vec![];
    for (i, (input, out)) in rows.iter().enumerate() {
        if out["verdict"] != "Committed" {
            continue;
        }
        for (j, v) in input["writes"]
            .as_array()
            .ok_or("missing values")?
            .iter()
            .enumerate()
        {
            let key =
                u8::try_from(v["key"].as_u64().ok_or("missing key")?).map_err(|_| "key range")?;
            queries.push((
                VersionId {
                    transaction: i as u64 + 1,
                    ordinal: j as u16,
                },
                key,
            ));
        }
    }
    if !matches!(queries.len(), 2048 | 4608 | 6144) {
        return Err("unexpected version count".into());
    }
    Ok(queries)
}

fn request(requests: &[(VersionId, u8)], probe: Probe, i: usize) -> sector::Request {
    use sector::Request::{Point, Version};
    let (id, key) = requests[(997 * i + 17) % requests.len()];
    let through = id.transaction;
    match probe {
        Probe::Exact => Version(id),
        Probe::Latest => Point {
            key,
            through,
            select: Select::Latest,
        },
        Probe::Effective => Point {
            key: if i.is_multiple_of(31) { 255 } else { key },
            through,
            select: Select::Effective([9, 10, 14, 19, 20][i % 5]),
        },
        Probe::Repeat => Version(requests[0].0),
    }
}

fn sweep(
    live: &Reader,
    meter: &Meter,
    requests: &[(VersionId, u8)],
    probe: Probe,
    width: usize,
) -> Result<Pass> {
    let mut round = checked(live.start(if width == 512 {
        Access::Sector
    } else {
        Access::Page
    }))?;
    let mut answers = Vec::with_capacity(requests.len());
    let before = meter.snapshot()?;
    let start = Instant::now();
    for i in 0..requests.len() {
        let doc = match request(requests, probe, i) {
            sector::Request::Version(id) => Some(checked(round.version(id))?),
            sector::Request::Point {
                key,
                through,
                select,
            } => checked(round.point(key, through, select))?,
        };
        answers.push(doc);
    }
    let read_ns = ns(start);
    let after = meter.snapshot()?;
    let start = Instant::now();
    let v = checked(round.finish())?;
    let scrub_ns = ns(start);
    let finished = meter.snapshot()?;
    let bill = Bill {
        data: v.data,
        routes: v.routes,
        cached_sectors: v.cached_sectors,
        credited_sectors: v.credited_sectors,
        scrub_reads: v.scrub_reads,
        scrub_bytes: v.scrub_bytes,
        missing_bytes: v.missing_bytes,
    };
    Ok(Pass {
        probe,
        width,
        requests: requests.len(),
        hits: answers.iter().flatten().count(),
        answers_sha256: sha(&encode(&json!(answers))?),
        bill,
        before,
        after,
        finished,
        read_ns,
        scrub_ns,
    })
}

fn arm(root: &Path, meter: &Meter, h: &value::History, k: usize, source: &[u8]) -> Result<Arm> {
    let shape = h.shape;
    let dir = root.join(format!("{shape:?}-{k}"));
    let domain = StoreId(h.source.domain);
    let start = Instant::now();
    let b = checked(sector::pack(domain, k, EPOCH, source))?;
    let build_ns = ns(start);
    let start = Instant::now();
    mkdir(&dir)?;
    for (i, p) in b.packs.iter().enumerate() {
        save(&dir.join(format!("{i}.pack")), p)?;
    }
    for i in 0..3 {
        save(&dir.join(format!("{i}.keys")), &b.routes)?;
    }
    sync(&dir)?;
    for i in 0..3 {
        save(&dir.join(format!("{i}.root")), &b.root)?;
    }
    sync(&dir)?;
    sync(root)?;
    let install_ns = ns(start);
    let root_sha256 = sha(&b.root);
    drop(b);
    let positions = if shape == Shape::Abandon { 512 } else { 1536 };
    let chosen = Choice {
        domain,
        k,
        epoch: EPOCH,
        positions,
        root_sha256: &root_sha256,
    };
    let requests = queries(source)?;
    let mut acquisitions = vec![];
    for missing in [0, 3] {
        let start = Instant::now();
        let (live, restored) = checked(chosen.open(&dir, missing))?;
        let elapsed_ns = ns(start);
        if restored != source {
            return Err("replay changed transcript".into());
        }
        let alignment = live.alignment().ok_or("missing direct alignment")?;
        let mut passes = Vec::new();
        for (i, mode) in MODES.into_iter().enumerate() {
            let order = if (k + i + missing as usize).is_multiple_of(2) {
                [512, 4096]
            } else {
                [4096, 512]
            };
            for width in order {
                passes.push(sweep(&live, meter, &requests, mode, width)?);
            }
            if passes[2 * i].answers_sha256 != passes[2 * i + 1].answers_sha256 {
                return Err("answer depends on read size".into());
            }
        }
        acquisitions.push(Acquisition {
            missing,
            memory: alignment.memory,
            offset: alignment.offset,
            read: alignment.read,
            source_sha256: sha(&restored),
            elapsed_ns,
            passes,
        });
    }
    Ok(Arm {
        shape,
        k,
        root_sha256,
        install_ns,
        build_ns,
        acquisitions,
    })
}

pub fn run(prior: &Path, pin: &str, root: &Path) -> Result<Value> {
    let raw = pinned(&prior.join("report.json"), pin, 4 << 20)?;
    let r: value::Report = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if r.schema != value::SCHEMA
        || r.qualification != "none"
        || r.profile != order::PROFILE
        || r.histories.iter().map(|h| h.shape).ne(SHAPES)
    {
        return Err("wrong value source".into());
    }
    mkdir(root)?;
    let meter = Meter::discover(root)?;
    let mut arms = vec![];
    for h in &r.histories {
        let source = pinned(
            &prior.join(format!("{:?}/source.json", h.shape)),
            &h.source.source_sha256,
            8 << 20,
        )?;
        for k in [2, 3] {
            arms.push(
                arm(root, &meter, h, k, &source).map_err(|e| format!("{:?}/{k}: {e}", h.shape))?,
            );
        }
    }
    let report = Report {
        schema: SCHEMA.into(),
        qualification: "none".into(),
        profile: order::PROFILE.into(),
        binary_sha256: sha(&std::env::current_exe()
            .and_then(fs::read)
            .map_err(|e| e.to_string())?),
        value_sha256: pin.into(),
        device: meter.device(),
        arms,
    };
    let bytes = encode(&report)?;
    save(&root.join("report.json"), &bytes)?;
    sync(root)?;
    Ok(
        json!({"schema":SCHEMA,"qualification":"none","sha256":sha(&bytes),"arms":report.arms.len()}),
    )
}
