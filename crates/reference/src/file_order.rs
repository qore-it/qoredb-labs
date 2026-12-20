//! Device prerequisite only. Authority stays with the pinned, closed wave study.
mod device;

use crate::{Result, encode, mkdir, ns, save, sha};
use qoredb::{
    StoreId,
    handoff::branches::Select,
    quorum::{
        Config, Design, Failure, Packet, Response,
        indexed::{self, Image, Reader},
    },
};
use qoredb_goals::order::{
    self, Exchange,
    file::{self, Facts, Incident, Loss, Readback, Report, Sample},
    wave::{self, SHAPES, Shape},
};
use qoredb_reference::checked;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
    time::Instant,
};

fn io<T>(r: std::io::Result<T>) -> Result<T> {
    r.map_err(|e| e.to_string())
}

pub(crate) fn pinned(path: &Path, digest: &str, max: u64) -> Result<Vec<u8>> {
    let meta = io(path.symlink_metadata())?;
    if !meta.is_file() || meta.len() > max {
        return Err("wrong input file".into());
    }
    let mut bytes = vec![];
    io(io(File::open(path))?.take(max + 1).read_to_end(&mut bytes))?;
    if bytes.len() as u64 != meta.len() || sha(&bytes) != digest {
        return Err("changed wave evidence".into());
    }
    Ok(bytes)
}

pub(crate) fn build(input: &Path, source: &wave::Report, shape: Shape) -> Result<Image> {
    let (i, s) = source
        .samples
        .iter()
        .enumerate()
        .find(|(_, s)| {
            s.case.path == wave::Path::InlineSeal && s.case.shape == shape && s.case.repeat == 0
        })
        .ok_or("no inline sample")?;
    let raw = pinned(
        &input.join(format!("wave-{i:03}.json")),
        &s.wire_sha256,
        2 << 20,
    )?;
    let calls: Vec<Exchange> = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    let config = Config {
        domain: StoreId(source.domain),
        generation: 1,
        design: Design::Complete,
        placement: [10, 20, 30],
    };
    from_trace(config, &calls, s.case.releases())
}

pub(crate) fn from_trace(config: Config, calls: &[Exchange], releases: usize) -> Result<Image> {
    let mut traces = [vec![], vec![]];
    for e in calls {
        let Some(reply) = &e.response else {
            continue;
        };
        let req: Value = serde_json::from_str(&e.request).map_err(|e| e.to_string())?;
        let member = req["member"]
            .as_u64()
            .filter(|m| *m < 2)
            .ok_or("bad member")? as usize;
        let packet: Packet = serde_json::from_str(&e.request).map_err(|e| e.to_string())?;
        let response: Response = serde_json::from_str(reply).map_err(|e| e.to_string())?;
        traces[member].push((checked(packet.logical_offer())?, response));
    }
    let one = checked(indexed::capture(config, 2, 0, &traces[0]))?;
    let two = checked(indexed::capture(config, 2, 1, &traces[1]))?;
    if one.records != two.records || one.anchor != two.anchor || one.records.len() != releases {
        return Err("voters have different durable inputs".into());
    }
    Ok(one)
}

fn open(path: &Path, image: &Image) -> Result<Reader> {
    checked(Reader::open(io(File::open(path))?, &image.anchor))
}

fn probe(path: &Path, image: &Image) -> Result<Readback> {
    let start = Instant::now();
    let mut reader = open(path, image)?;
    let open_ns = ns(start);
    let start = Instant::now();
    checked(reader.verify())?;
    let verify_ns = ns(start);
    let start = Instant::now();
    let end = reader.tip().slot;
    let mut cuts = vec![];
    for through in 0..=end {
        cuts.push(sha(&encode(&checked(reader.feed(through))?)?));
    }
    let feed_bytes = reader.take_bytes();
    let mut results = vec![];
    let mut hits = 0;
    for through in 0..=end {
        for key in (0..48).chain(128..176).chain([63, 254]) {
            for select in [Select::Latest, Select::Effective(1), Select::Effective(10)] {
                let doc = checked(reader.point(through, key, select))?;
                hits += u64::from(doc.is_some());
                results.push((through, key, select, doc));
            }
        }
    }
    let point_bytes = reader.take_bytes();
    let mut retries = vec![];
    for (i, (id, raw)) in image.bindings.iter().enumerate() {
        if checked(reader.retry(i as u64, *id, raw))?.is_some() {
            return Err("future retry".into());
        }
        let d = checked(reader.retry(end, *id, raw))?.ok_or("missing committed outcome")?;
        if reader.retry(end, *id, b"changed") != Err(Failure::Invalid) {
            return Err("unbound replay".into());
        }
        retries.push(d);
    }
    if checked(reader.retry(end, 999, b"absent"))?.is_some() {
        return Err("invented receipt".into());
    }
    let retry_bytes = reader.take_bytes();
    let query_ns = ns(start);
    let bytes = io(fs::read(path))?;
    let facts = Facts {
        file_sha256: sha(&bytes),
        bytes: bytes.len() as u64,
        directory_bytes: reader.directory_bytes(),
        verified_body_bytes: bytes.len() as u64 - reader.directory_bytes(),
        cuts,
        feed_bytes,
        point_sha256: sha(&encode(&json!(results))?),
        point_queries: results.len() as u64,
        point_hits: hits,
        point_bytes,
        retry_sha256: sha(&encode(&json!(retries))?),
        retry_bytes,
        changed_refusals: end,
    };
    Ok(Readback {
        open_ns,
        verify_ns,
        query_ns,
        facts,
    })
}

fn challenge(
    root: &Path,
    shape: Shape,
    image: &Image,
    donor: &Reader,
    faults: &mut Vec<Incident>,
) -> Result<()> {
    for missing in 1..(1u8 << image.records.len()) {
        for loss in [Loss::Directory, Loss::Body, Loss::Both] {
            let mut entire = image.records.clone();
            for (i, record) in entire.iter_mut().enumerate() {
                if missing & (1 << i) == 0 {
                    continue;
                }
                if loss != Loss::Body {
                    record[..4096].fill(0);
                }
                if loss != Loss::Directory {
                    record[4096..].fill(0);
                }
            }
            let damaged = entire.concat();
            for pending in [0, 1, 8] {
                let dir = root.join(format!("gap-{:03}", faults.len()));
                mkdir(&dir)?;
                let before = dir.join("before");
                save(&before, &damaged)?;
                match open(&before, image) {
                    Err(_) if loss != Loss::Body => {}
                    Ok(r) if loss == Loss::Body && r.verify().is_err() => {}
                    _ => return Err("missing coverage not detected".into()),
                }
                let after = dir.join("after");
                let file = io(File::create_new(&after))?;
                io(std::os::unix::fs::FileExt::write_all_at(&file, &damaged, 0))?;
                io(file.sync_all())?;
                let coverage = checked(donor.repair_copy(&file, pending))?;
                drop(file);
                let actual = io(fs::read(&after))?;
                if coverage.restored {
                    let mut ready = open(&after, image)?;
                    checked(ready.verify())?;
                    let mut controls = open(&root.join(format!("donor-{shape:?}")), image)?;
                    for through in 0..=ready.tip().slot {
                        if checked(ready.feed(through))? != checked(controls.feed(through))? {
                            return Err("wrong repaired prefix".into());
                        }
                    }
                    for (id, input) in &image.bindings {
                        let end = ready.tip().slot;
                        if checked(ready.retry(end, *id, input))?
                            != checked(controls.retry(end, *id, input))?
                        {
                            return Err("wrong repaired retry".into());
                        }
                    }
                } else if damaged != actual {
                    return Err("failed coverage changed target".into());
                }
                faults.push(Incident {
                    shape,
                    loss,
                    missing,
                    pending,
                    damaged_sha256: sha(&damaged),
                    positions: coverage.positions,
                    transferred: coverage.transferred,
                    restored: coverage.restored,
                    final_sha256: sha(&actual),
                });
            }
        }
    }
    Ok(())
}

pub fn run(input: &Path, pin: &str, root: &Path) -> Result<Value> {
    let bytes = pinned(&input.join("report.json"), pin, 4 << 20)?;
    let source: wave::Report = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if source.schema != wave::SCHEMA
        || source.profile != order::PROFILE
        || source.qualification != "none"
        || !source.samples.iter().map(|s| s.case).eq(wave::schedule())
    {
        return Err("wrong generated source".into());
    }
    let images = SHAPES
        .into_iter()
        .map(|s| build(input, &source, s))
        .collect::<Result<Vec<_>>>()?;
    mkdir(root)?;
    let mut samples = vec![];
    for (i, case) in file::schedule().into_iter().enumerate() {
        let dir = root.join(format!("pair-{i:03}"));
        mkdir(&dir)?;
        let image = &images[SHAPES.iter().position(|&s| s == case.shape).expect("shape")];
        let timing = device::measure(&dir, case, &image.records)
            .map_err(|e| format!("pair {i} {case:?}: {e}"))?;
        let reads = [
            probe(&dir.join("0.run"), image)?,
            probe(&dir.join("1.run"), image)?,
        ];
        if reads[0].facts != reads[1].facts {
            return Err("different reads".into());
        }
        samples.push(Sample {
            case,
            timing,
            reads,
        });
    }
    let mut faults = vec![];
    for (shape, image) in SHAPES.into_iter().zip(&images) {
        let path = root.join(format!("donor-{shape:?}"));
        save(&path, &image.records.concat())?;
        let donor = open(&path, image)?;
        challenge(root, shape, image, &donor, &mut faults)?;
    }
    let binary_sha256 = sha(&io(std::env::current_exe().and_then(fs::read))?);
    let report = Report {
        schema: file::SCHEMA.into(),
        profile: order::PROFILE.into(),
        qualification: "none".into(),
        binary_sha256,
        wave_sha256: pin.into(),
        domain: source.domain,
        samples,
        faults,
    };
    let raw = encode(&report)?;
    save(&root.join("report.json"), &raw)?;
    Ok(
        json!({"schema":file::SCHEMA,"samples":report.samples.len(),"incidents":report.faults.len(),"sha256":sha(&raw),"qualification":"none"}),
    )
}
