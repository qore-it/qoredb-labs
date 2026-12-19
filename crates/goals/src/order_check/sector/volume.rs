//! Rebuild the complete ordered source, then check each generation and global answer.
use super::*;
use history::waves::series::{Series, irregular};
use mount::price::volume::{self as cost, Volume};
use order::sector::volume as wire;

mod access;
pub(in crate::order_check) mod admit;
pub(in crate::order_check) mod columns;
pub(in crate::order_check) mod custody;
mod directory;
pub(in crate::order_check) mod fence;
pub(in crate::order_check) mod overlap;
pub(in crate::order_check) mod pair;
pub(in crate::order_check) mod readback;
pub(in crate::order_check) mod retire;

fn inventory(dir: &Path, count: usize) -> Result<()> {
    require(
        dir.symlink_metadata()?.is_dir() && fs::read_dir(dir)?.count() == count,
        "directory inventory",
    )
}

fn physical(path: &Path, bytes: &[u8], seen: &mut BTreeSet<(u64, u64)>) -> Result<()> {
    let meta = path.symlink_metadata()?;
    require(
        meta.is_file() && meta.nlink() == 1 && seen.insert((meta.dev(), meta.ino())),
        "aliased directory file",
    )?;
    require(
        pinned(path, &sha256_hex(bytes), 64 << 20)? == bytes,
        "different directory file",
    )
}

fn validate_source(
    dir: &Path,
    h: &wire::History,
    files: &mut BTreeSet<(u64, u64)>,
) -> Result<Series> {
    inventory(dir, 3)?;
    require(
        dir.join("quorum").symlink_metadata()?.is_dir(),
        "directory inventory: quorum",
    )?;
    let observed = &h.source;
    let s = irregular(observed.domain, h.dense)?;
    require(
        s.rows.len() == wire::GROUP * wire::SLOTS
            && s.documents.len() == wire::GROUP * 4608
            && s.head == observed.head
            && s.feeds == observed.feeds
            && s.source_sha256 == observed.source_sha256
            && s.points_sha256 == observed.points_sha256
            && s.retries_sha256 == observed.retries_sha256,
        "directory source: scalar history",
    )?;
    require(
        [
            observed.elapsed_ns,
            observed.reopen_ns,
            h.install_ns,
            h.build_ns,
        ]
        .into_iter()
        .all(|x| CLOCK.contains(&x)),
        "directory timing",
    )?;
    physical(
        &dir.join("source.json"),
        &serde_json::to_vec(&s.rows)?,
        files,
    )?;
    Ok(s)
}

fn verify_files<'a>(
    dir: &Path,
    parts: &[encoding::Expected],
    h: &'a wire::History,
    s: &Series,
    files: &mut BTreeSet<(u64, u64)>,
) -> Result<Volume<'a>> {
    inventory(dir, 11)?;
    let root = parts
        .iter()
        .flat_map(|p| p.root.iter().copied())
        .collect::<Vec<_>>();
    let keys = parts
        .iter()
        .flat_map(|p| p.routes.iter().copied())
        .collect::<Vec<_>>();
    require(sha256_hex(&root) == h.root_sha256, "directory root")?;
    for i in 0..3 {
        physical(&dir.join(format!("{i}.root")), &root, files)?;
        physical(&dir.join(format!("{i}.keys")), &keys, files)?;
    }
    let pack = parts.iter().map(|p| p.packs[0].len()).sum::<usize>();
    for i in 0..5 {
        let bytes = parts
            .iter()
            .flat_map(|p| p.packs[i].iter().copied())
            .collect::<Vec<_>>();
        require(bytes.len() == pack, "directory inventory: unequal packs")?;
        physical(&dir.join(format!("{i}.pack")), &bytes, files)?;
    }
    Ok(Volume {
        history: h,
        pack: pack as u128,
        keys: keys.len() as u128,
        root: root.len() as u128,
        versions: s.documents.len() as u128,
    })
}

fn sweeps<'a>(
    open: &'a wire::Open,
    index: usize,
    traces: &[access::Trace],
    flags: &[bool],
    n: usize,
    prior: &mut Option<&'a data::Counters>,
) -> Result<Vec<Value>> {
    let mut out = vec![];
    require(
        open.sweeps.len() == wire::WORK.len() * 2,
        "directory schedule: sweeps",
    )?;
    for (i, s) in open.sweeps.iter().enumerate() {
        let width = if (i / 2 + i % 2 + index).is_multiple_of(2) {
            512
        } else {
            4096
        };
        require(
            s.work == wire::WORK[i / 2] && s.width == width,
            "directory schedule: probe",
        )?;
        let t = &traces[i / 2];
        require(t.digest == s.answers_sha256, "directory answers")?;
        require(t.bill(flags, open.missing) == s.charge, "directory charge")?;
        require(CLOCK.contains(&s.elapsed_ns), "directory timing: read")?;
        let calls = s.charge.keys + s.charge.data.iter().sum::<u64>();
        let bytes = calls * width as u64;
        if let Some(p) = prior {
            counters::compare(p, &s.before, n, 0, 0)?;
        }
        counters::compare(&s.before, &s.after, n, bytes, calls)?;
        *prior = Some(&s.after);
        let layers = s
            .before
            .layers
            .iter()
            .zip(&s.after.layers)
            .map(|(a, b)| 512 * (b.sectors - a.sectors))
            .collect::<Vec<_>>();
        out.push(json!({"mode":s.work,"width":width,"elapsed_ns":s.elapsed_ns,"charge":s.charge,
            "answers_sha256":s.answers_sha256,"requested_bytes":bytes,"task_bytes":s.after.task_bytes-s.before.task_bytes,
            "layers":layers}));
    }
    Ok(out)
}

fn check(r: &wire::Report, root: &Path, baseline: &Value) -> Result<Value> {
    inventory(root, 3)?;
    let mut domains = BTreeSet::new();
    let mut files = BTreeSet::new();
    let mut previous = None;
    let mut inputs = vec![];
    let mut cases = vec![];
    for (h, dense) in r.histories.iter().zip([false, true]) {
        require(
            h.dense == dense && h.opens.len() == 4 && domains.insert(h.source.domain),
            "directory schedule: history",
        )?;
        let dir = root.join(if dense { "scattered" } else { "sparse" });
        let s = validate_source(&dir, h, &mut files)?;
        let parts = encoding::sequence(h.source.domain, 3, wire::EPOCH, &s.rows)?;
        let v = verify_files(&dir.join("volume"), &parts, h, &s, &mut files)?;
        let traces = access::all(&s)?;
        let mut opens = vec![];
        let mut align = None;
        for (i, (a, (missing, patches))) in h
            .opens
            .iter()
            .zip([(0, false), (0, true), (3, true), (3, false)])
            .enumerate()
        {
            require(
                a.patches == patches && a.missing == missing,
                "directory schedule: acquisition",
            )?;
            let [mem, offset, read] = a.alignment;
            require(
                mem.is_power_of_two()
                    && mem <= 4096
                    && offset.is_power_of_two()
                    && read.is_power_of_two()
                    && read <= 512
                    && read <= offset
                    && *align.get_or_insert(a.alignment) == a.alignment,
                "directory schedule: alignment",
            )?;
            require(CLOCK.contains(&a.elapsed_ns), "directory timing: open")?;
            let (expected, flags) = directory::bytes(&parts, &s, patches)?;
            require(a.directory == expected, "directory bytes")?;
            let passes = sweeps(a, i, &traces, &flags, r.device.layers.len(), &mut previous)?;
            let omitted = u128::from(missing.count_ones());
            opens.push(json!({"missing":missing,"patches":patches,"selected":flags,"bytes":expected.len(),
                "directory_sha256":sha256_hex(&expected),"recheck_bytes":v.pack*(5-omitted)+v.root+v.keys,
                "missing_pack_bytes":v.pack*omitted,"elapsed_ns":a.elapsed_ns,"sweeps":passes}));
        }
        cases.push(json!({"dense":dense,"decisions":s.rows.len(),"committed":s.documents.len(),"feeds":s.feeds.len(),
            "payload_bytes":s.documents.len()*472,"head":s.head,"history_ns":h.source.elapsed_ns,"reopen_ns":h.source.reopen_ns,
            "root_bytes":v.root,"pack_bytes":v.pack,"key_bytes":v.keys,"retained_bytes":v.pack*5+3*(v.root+v.keys),
            "build_ns":h.build_ns,"install_ns":h.install_ns,"opens":opens}));
        inputs.push(v);
    }
    Ok(
        json!({"schema":"qoredb-goals/verify-directory/v1","qualification":"none","verified":true,
        "files":files.len(),"routes_sha256":r.routes_sha256,"histories":cases,"device":r.device,
        "capacity":cost::compare(&inputs,baseline)?,
        "limits":[
            "Two generated Guarded histories. All 8 segments are ordered within one already selected volume; no outer authority or arbitrary-length routing.",
            "Scalar replay checks canonical sources, not durable votes. Immutable packed files, public fixture keys, no live publication or erasure claim.",
            "Block counters and times are observations only. The 512 B price and independent placement are conditional."
        ]}),
    )
}

fn verified(
    cli: &Cli,
    root: &Path,
    raw: &[u8],
    pin: &str,
    bin: &str,
) -> Result<(wire::Report, Value, Value)> {
    let r: wire::Report = serde_json::from_slice(raw)?;
    require(
        r.schema == wire::SCHEMA
            && r.qualification == "none"
            && r.profile == order::PROFILE
            && r.histories.len() == 2,
        "wrong directory experiment",
    )?;
    pinned(Path::new(required(cli, bin)?), &r.binary_sha256, 256 << 20)?;
    counters::device(&r.device)?;
    let parent = Path::new(required(cli, "routes")?);
    require(parent.symlink_metadata()?.is_dir(), "bad route trial")?;
    let raw = pinned(&parent.join("report.json"), &r.routes_sha256, 4 << 20)?;
    let (prior, baseline) =
        projection::verified(cli, parent, &raw, &r.routes_sha256, "routes-bin")?;
    let mut result = check(&r, root, &baseline)?;
    result["report_sha256"] = json!(pin);
    result["prior_placements"] = json!(
        prior["intersections"]
            .as_array()
            .ok_or_else(|| bad("no route control"))?
            .len()
    );
    Ok((r, result, baseline))
}

pub(in crate::order_check) fn run(
    cli: &Cli,
    root: &Path,
    raw: &[u8],
    pin: &str,
) -> Result<ExitCode> {
    let (_, result, _) = verified(cli, root, raw, pin, "bin")?;
    if cli.json {
        print_json(&result)?;
    } else {
        println!("Verified guarded cross-generation directories · {pin}");
    }
    Ok(ExitCode::SUCCESS)
}
