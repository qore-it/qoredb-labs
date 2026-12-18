//! Reopen the original D051 files. No audit credit is claimed during these probes.
use super::*;
use order::sector::projection as data;

fn run_pass(
    index: &sector::Lookup,
    meter: &Meter,
    inputs: &[(VersionId, u8)],
    previous: &Pass,
) -> Result<data::Pass> {
    let probe = previous.probe;
    let width = previous.width;
    let access = match width {
        512 => Access::Sector,
        4096 => Access::Page,
        _ => return Err("unknown width".into()),
    };
    let mut data = [0; 5];
    let mut routes = 0;
    let mut answers = Vec::with_capacity(inputs.len());
    let before = meter.snapshot()?;
    let start = Instant::now();
    for i in 0..inputs.len() {
        let got = checked(index.query(request(inputs, probe, i), access))?;
        for (dst, v) in data.iter_mut().zip(got.data) {
            *dst += v;
        }
        routes += got.routes;
        answers.push(got.document);
    }
    let read_ns = ns(start);
    let after = meter.snapshot()?;
    let answers_sha256 = sha(&encode(&json!(answers))?);
    if answers_sha256 != previous.answers_sha256
        || data != previous.bill.data
        || routes
            != if index.folded() {
                0
            } else {
                previous.bill.routes
            }
    {
        return Err("projection changed selection or paid reads".into());
    }
    Ok(data::Pass {
        probe,
        width,
        requests: inputs.len(),
        hits: answers.iter().flatten().count(),
        answers_sha256,
        routes,
        data,
        before,
        after,
        read_ns,
    })
}

fn project(
    meter: &Meter,
    dir: &Path,
    h: &value::History,
    a: &Arm,
    inputs: &[(VersionId, u8)],
) -> Result<Vec<data::Index>> {
    let shape = h.shape;
    let k = a.k;
    let chosen = Choice {
        domain: StoreId(h.source.domain),
        epoch: EPOCH,
        k,
        positions: if shape == Shape::Abandon { 512 } else { 1536 },
        root_sha256: &a.root_sha256,
    };
    let mut indexes = vec![];
    if a.acquisitions.len() != 2 {
        return Err("missing reference opens".into());
    }
    for (prior, missing) in a.acquisitions.iter().zip([0, 3]) {
        if prior.missing != missing || prior.passes.len() != 8 {
            return Err("invalid read control".into());
        }
        let start = Instant::now();
        let index = checked(chosen.lookup(dir, missing))?;
        let elapsed_ns = ns(start);
        let align = index.alignment.ok_or("missing read alignment")?;
        let mut passes = vec![];
        for pass in &prior.passes {
            passes.push(run_pass(&index, meter, inputs, pass)?);
        }
        indexes.push(data::Index {
            shape,
            k,
            missing,
            root_sha256: a.root_sha256.clone(),
            alignment: [align.memory, align.offset, align.read],
            elapsed_ns,
            folded: index.folded(),
            description: index.description().to_vec(),
            passes,
        });
    }
    Ok(indexes)
}

pub(crate) fn run(prior: &Path, pin: &str, values: &Path, root: &Path) -> Result<Value> {
    let raw = pinned(&prior.join("report.json"), pin, 4 << 20)?;
    let r: Report = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    let bytes = pinned(&values.join("report.json"), &r.value_sha256, 4 << 20)?;
    let v: value::Report = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if r.schema != SCHEMA
        || r.profile != order::PROFILE
        || r.qualification != "none"
        || r.arms.len() != 8
        || v.schema != value::SCHEMA
        || v.profile != order::PROFILE
        || v.qualification != "none"
        || v.histories.iter().map(|h| h.shape).ne(SHAPES)
    {
        return Err("invalid sector chain".into());
    }
    let meter = Meter::discover(prior)?;
    mkdir(root)?;
    let mut indexes = vec![];
    for (i, h) in v.histories.iter().enumerate() {
        let shape = h.shape;
        let bytes = pinned(
            &values.join(format!("{shape:?}/source.json")),
            &h.source.source_sha256,
            8 << 20,
        )?;
        let inputs = queries(&bytes)?;
        for k in [2, 3] {
            let a = &r.arms[2 * i + k - 2];
            if a.shape != shape || a.k != k {
                return Err("invalid sector layout".into());
            }
            let dir = prior.join(format!("{shape:?}-{k}"));
            if encode(&Meter::discover(&dir)?.device())? != encode(&meter.device())? {
                return Err("moved sector files".into());
            }
            indexes.extend(project(&meter, &dir, h, a, &inputs)?);
        }
    }
    let report = data::Report {
        schema: data::SCHEMA.into(),
        qualification: "none".into(),
        profile: order::PROFILE.into(),
        binary_sha256: sha(&std::env::current_exe()
            .and_then(fs::read)
            .map_err(|e| e.to_string())?),
        sector_sha256: pin.into(),
        device: meter.device(),
        indexes,
    };
    let bytes = encode(&report)?;
    save(&root.join("report.json"), &bytes)?;
    sync(root)?;
    Ok(
        json!({"schema":data::SCHEMA,"qualification":"none","sha256":sha(&bytes),"indexes":report.indexes.len()}),
    )
}
