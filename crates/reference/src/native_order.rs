//! Build and reopen the experimental representation from the two closed voters.
use crate::{Result, encode, file_order, mkdir, ns, save, sha};
use qoredb::{
    StoreId,
    handoff::branches::{Query, Select},
    quorum::{
        Config, Design, Failure,
        indexed::{
            Image,
            native::{Archive, Policy},
        },
    },
};
use qoredb_goals::{
    convergence::native::PLAN,
    order::{self, Exchange, lifecycle, native as data, wave::Shape},
};
use qoredb_reference::checked;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    path::Path,
    time::Instant,
};

fn input(root: &Path, source: &lifecycle::Report, shape: Shape) -> Result<Image> {
    let (i, s) = source
        .samples
        .iter()
        .enumerate()
        .find(|(_, s)| {
            !s.arm.frontier
                && !s.arm.passive
                && s.base.case.shape == shape
                && !s.base.case.pending
                && s.base.case.repeat == 0
        })
        .ok_or("missing D070 full control")?;
    let bytes = file_order::pinned(
        &root.join(format!("wave-{i:03}.json")),
        &s.base.history.wire_sha256,
        2 << 20,
    )?;
    let trace: Vec<Exchange> = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let cfg = Config {
        domain: StoreId(source.domain),
        generation: 1,
        design: Design::Complete,
        placement: [10, 20, 30],
    };
    let image = file_order::from_trace(cfg, &trace, 3)?;
    for (r, pin) in image.records.iter().zip(&s.base.records) {
        if sha(r) != *pin {
            return Err("changed D070 record".into());
        }
    }
    Ok(image)
}

fn probes(tape: &Archive, cut: u64, terms: &[String]) -> Result<Value> {
    let mut candidates = vec![];
    let mut answers = vec![];
    let (mut groups, mut bytes, mut hits) = (0, 0, 0);
    for term in terms {
        let q = Query {
            start: 0,
            end: 255,
            select: Select::Latest,
            text: Some(term.clone()),
        };
        let r = checked(tape.rank(cut, &q))?;
        groups += r.positions.len();
        bytes += r.input_bytes;
        hits += r.items.len();
        candidates.push(r.positions);
        let mut page = vec![];
        for hit in r.items {
            let d = hit.doc;
            let score = hit.score.ok_or("missing score")?;
            let text = d.edit.text().ok_or("unexpected hidden document")?;
            page.push((
                d.key,
                d.id.transaction,
                d.id.ordinal,
                score.numerator,
                score.denominator,
                sha(text.as_bytes()),
            ));
        }
        answers.push(page);
    }
    Ok(
        json!({"cut":cut,"queries":terms.len(),"groups":groups,"bytes":bytes,"hits":hits,
        "answers_sha256":sha(&encode(&answers)?),"candidates_sha256":sha(&encode(&candidates)?)}),
    )
}

fn reads(tape: &Archive, image: &Image) -> Result<(Vec<String>, String, String)> {
    let mut cuts = vec![];
    let mut points = vec![];
    for cut in 0..=24 {
        cuts.push(sha(&encode(&checked(tape.feed(cut))?)?));
        for key in (0..48).chain(128..176).chain([63, 254]) {
            for select in [Select::Latest, Select::Effective(1), Select::Effective(10)] {
                points.push((cut, key, select, checked(tape.point(cut, key, select))?));
            }
        }
    }
    let mut retries = vec![];
    for (i, (id, raw)) in image.bindings.iter().enumerate() {
        if checked(tape.retry(i as u64, *id, raw))?.is_some()
            || tape.retry(24, *id, b"different") != Err(Failure::Invalid)
        {
            return Err("wrong retry boundary".into());
        }
        retries.push(checked(tape.retry(24, *id, raw))?.ok_or("missing retry")?);
    }
    if tape.feed(25) != Err(Failure::Stale) || checked(tape.retry(24, 999, b"absent"))?.is_some() {
        return Err("read escaped selected coverage".into());
    }
    Ok((
        cuts,
        sha(&encode(&json!(points))?),
        sha(&encode(&json!(retries))?),
    ))
}

fn failures(tape: &Archive, bytes: &[u8], frames: [u64; 3]) -> Result<Value> {
    let mut at = 0;
    let mut states = vec![checked(tape.recovery(bytes, 0, 0))?];
    for n in frames {
        let end = at + n as usize;
        let mut damaged = bytes.to_vec();
        damaged[end - 65] ^= 1;
        if tape.recovery(&damaged, end, 0) != Err(Failure::Corrupt)
            || tape.recovery(bytes, end - 1, 0) != Err(Failure::Corrupt)
            || tape.recovery(bytes, end, 1) != Err(Failure::Limit)
        {
            return Err("unsafe interrupted frame or double debt".into());
        }
        let before = checked(tape.recovery(&bytes[..end - 1], at, 0))?;
        if states.last() != Some(&before) {
            return Err("partial append changed prefix".into());
        }
        states.push(checked(tape.recovery(bytes, end, 0))?);
        at = end;
    }
    if tape.recovery(bytes, bytes.len() - 1, 0) != Err(Failure::Corrupt)
        || tape.recovery(bytes, bytes.len(), 9) != Err(Failure::Limit)
    {
        return Err("invalid terminal recovery".into());
    }
    states.push(checked(tape.recovery(bytes, bytes.len(), 8))?);
    Ok(json!(states))
}

fn measure(
    root: &Path,
    image: &Image,
    shape: Shape,
    policy: Policy,
    member: u8,
) -> Result<data::Sample> {
    let code = policy.code();
    let path = root.join(format!("{shape:?}-{code}-{member}.q71"));
    let start = Instant::now();
    let original = checked(Archive::build(image, member, policy))?;
    let pieces = checked(original.frames())?;
    let frames = std::array::from_fn(|i| pieces[i].len() as u64);
    let terminal = checked(original.terminal())?;
    let mut bytes = pieces.concat();
    bytes.extend(&terminal);
    let prepare_ns = ns(start);
    drop(original);
    save(&path, &bytes)?;
    let file = File::open(&path).map_err(|e| e.to_string())?;
    let start = Instant::now();
    let tape = checked(Archive::open(&file, &image.anchor, member, policy))?;
    let open_ns = ns(start);
    let recovery = failures(&tape, &bytes, frames)?;
    let start = Instant::now();
    let (cuts, point_sha256, retry_sha256) = reads(&tape, image)?;
    let lookup_ns = ns(start);
    let hit = order::payload(0, 0, 472)
        .split_ascii_whitespace()
        .next()
        .ok_or("missing probe")?
        .to_owned();
    let pair = [hit, "absent-d070".to_string()];
    let terms = checked(tape.terms())?
        .into_iter()
        .chain((0..256).map(|i| format!("probe-absent-{i}")))
        .collect::<Vec<_>>();
    let mut rank_ns = [0; 4];
    let mut results = vec![];
    for (i, cut) in [8, 16, 24, 24].into_iter().enumerate() {
        let start = Instant::now();
        results.push(probes(&tape, cut, if i == 3 { &terms } else { &pair })?);
        rank_ns[i] = ns(start);
    }
    Ok(data::Sample {
        shape,
        member,
        policy: code,
        file_sha256: sha(&bytes),
        frames,
        widths: tape.widths().try_into().map_err(|_| "wrong width count")?,
        seal: terminal.len() as u64,
        prepare_ns,
        open_ns,
        lookup_ns,
        rank_ns,
        cuts,
        point_sha256,
        retry_sha256,
        probes: Value::Array(results),
        recovery,
    })
}

pub(crate) fn run(source: &Path, pin: &str, root: &Path) -> Result<Value> {
    let plan: Value = serde_json::from_slice(PLAN).map_err(|e| e.to_string())?;
    if plan["source_sha256"] != pin {
        return Err("not the frozen native input".into());
    }
    let raw = file_order::pinned(&source.join("report.json"), pin, 4 << 20)?;
    let report: lifecycle::Report = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if report.schema != lifecycle::SCHEMA
        || report.qualification != "none"
        || report.samples.len() != 48
    {
        return Err("wrong lifecycle source".into());
    }
    mkdir(root)?;
    let binary = std::env::current_exe()
        .and_then(fs::read)
        .map_err(|e| e.to_string())?;
    let mut samples = vec![];
    for shape in data::SHAPES {
        let image = input(source, &report, shape)?;
        for policy in [
            Policy::Scan,
            Policy::Eight,
            Policy::Twelve,
            Policy::Sixteen,
            Policy::Adaptive,
        ] {
            for id in 0..2 {
                samples.push(measure(root, &image, shape, policy, id)?);
            }
        }
    }
    let out = data::Report {
        schema: data::SCHEMA.into(),
        qualification: "none".into(),
        plan_sha256: sha(PLAN),
        source_sha256: pin.into(),
        binary_sha256: sha(&binary),
        domain: report.domain,
        samples,
    };
    let raw = encode(&out)?;
    if raw.len() > 4 << 20 {
        return Err("native evidence too large".into());
    }
    save(&root.join("report.json"), &raw)?;
    Ok(
        json!({"schema":out.schema,"qualification":"none","plan_sha256":out.plan_sha256,
        "source_sha256":pin,"sha256":sha(&raw),"binary_sha256":out.binary_sha256,"samples":out.samples.len()}),
    )
}
