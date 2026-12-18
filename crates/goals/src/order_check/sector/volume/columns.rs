//! Independent cross-volume order, directory, physical reads and costs.
use super::super::encoding::{Expected, sequence};
use super::*;
use cost::columns as prices;
use wire::columns as report;
mod encoding;

pub(super) fn check_halves(
    dir: &Path,
    parts: &[Expected],
    seen: &mut BTreeSet<(u64, u64)>,
) -> Result<[u128; 3]> {
    inventory(dir, 2)?;
    let mut layout = None;
    for (i, half) in parts.as_chunks::<4>().0.iter().enumerate() {
        let sub = dir.join(i.to_string());
        inventory(&sub, 11)?;
        let table = half
            .iter()
            .flat_map(|a| a.routes.iter().copied())
            .collect::<Vec<_>>();
        let book = half
            .iter()
            .flat_map(|a| a.root.iter().copied())
            .collect::<Vec<_>>();
        for j in 0..3 {
            physical(&sub.join(format!("{j}.keys")), &table, seen)?;
            physical(&sub.join(format!("{j}.root")), &book, seen)?;
        }
        for j in 0..5 {
            let bytes = half
                .iter()
                .flat_map(|a| a.packs[j].iter().copied())
                .collect::<Vec<_>>();
            let sizes = [bytes.len() as u128, table.len() as u128, book.len() as u128];
            require(
                *layout.get_or_insert(sizes) == sizes,
                "unequal column layout",
            )?;
            physical(&sub.join(format!("{j}.pack")), &bytes, seen)?;
        }
    }
    layout.ok_or_else(|| bad("missing split"))
}

fn validate<'a>(
    a: &'a report::Open,
    i: usize,
    t: &[access::Trace],
    maps: &encoding::Maps,
    layers: usize,
    prev: &mut Option<&'a data::Counters>,
) -> Result<Vec<Value>> {
    let [mem, off, read] = a.alignment;
    require(
        mem.is_power_of_two()
            && mem <= 4096
            && off.is_power_of_two()
            && read.is_power_of_two()
            && read <= 512
            && read <= off
            && CLOCK.contains(&a.elapsed_ns),
        "column acquisition",
    )?;
    require(
        maps.directories.as_slice() == a.directories,
        "column directory differs",
    )?;
    require(
        a.minimum == maps.minimum && maps.leaves.as_slice() == a.leaves,
        "column prefix differs",
    )?;
    require(
        a.sweeps.len() == wire::WORK.len() * 2,
        "column schedule: sweep count",
    )?;
    let mut out = vec![];
    for (j, s) in a.sweeps.iter().enumerate() {
        let width = if (i + j / 2 + j % 2).is_multiple_of(2) {
            512
        } else {
            4096
        };
        require(
            s.work == wire::WORK[j / 2] && s.width == width,
            "column schedule: probe",
        )?;
        let trace = &t[j / 2];
        require(trace.digest == s.answers_sha256, "column answers")?;
        require(
            s.prior_winners == trace.older
                && s.prior_probes == trace.older
                && s.cross_links == trace.links,
            "column predecessor accounting",
        )?;
        require(
            s.charge == trace.split_bill(&maps.resident, a.missing),
            "column charge",
        )?;
        require(CLOCK.contains(&s.elapsed_ns), "column timing")?;
        let calls = s.charge.keys + s.charge.data.iter().sum::<u64>();
        let bytes = calls * width as u64;
        if let Some(before) = prev {
            counters::compare(before, &s.before, layers, 0, 0)?;
        }
        counters::compare(&s.before, &s.after, layers, bytes, calls)?;
        *prev = Some(&s.after);
        let stack = s
            .before
            .layers
            .iter()
            .zip(&s.after.layers)
            .map(|(b, a)| 512 * (a.sectors - b.sectors))
            .collect::<Vec<_>>();
        out.push(json!({"mode":s.work,"width":width,"answers_sha256":s.answers_sha256,"charge":s.charge,
            "prior_winners":s.prior_winners,"prior_probes":s.prior_probes,"cross_links":s.cross_links,"elapsed_ns":s.elapsed_ns,
            "task_bytes":s.after.task_bytes-s.before.task_bytes,"requested_bytes":bytes,"layers":stack}));
    }
    Ok(out)
}

fn audit(r: &report::Report, root: &Path, old: &wire::Report, baseline: &Value) -> Result<Value> {
    inventory(root, 3)?;
    let mut cases = vec![];
    let mut observed = vec![];
    let mut seen = BTreeSet::new();
    let mut prev = None;
    for (h, prior) in r.histories.iter().zip(&old.histories) {
        require(
            h.dense == prior.dense && h.root_sha256 == prior.root_sha256 && h.opens.len() == 4,
            "column schedule: history",
        )?;
        require(CLOCK.contains(&h.split_ns), "column timing: split")?;
        let dir = root.join(if h.dense { "scattered" } else { "sparse" });
        let source = irregular(prior.source.domain, h.dense)?;
        let parts = sequence(prior.source.domain, 3, wire::EPOCH, &source.rows)?;
        let [pack, keys, book] = check_halves(&dir, &parts, &mut seen)?;
        let t = access::evaluate(&source, true)?;
        let mut opens = vec![];
        let mut alignment = None;
        for (i, a) in h.opens.iter().enumerate() {
            let (adaptive, missing) = [
                (false, [0, 0]),
                (true, [0, 0]),
                (true, [3, 12]),
                (false, [3, 12]),
            ][i];
            require(
                a.adaptive == adaptive
                    && a.missing == missing
                    && *alignment.get_or_insert(a.alignment) == a.alignment,
                "column schedule: open",
            )?;
            let maps = encoding::build(&parts, &source, adaptive)?;
            let sweeps = validate(a, i, &t, &maps, r.device.layers.len(), &mut prev)?;
            let unavailable = missing.iter().map(|m| m.count_ones() as u128).sum::<u128>() * pack;
            opens.push(json!({"adaptive":adaptive,"missing":missing,"minimum":a.minimum,"alignment":a.alignment,
                "open_ns":a.elapsed_ns,"checked_bytes":2*(5*pack+keys+book)-unavailable,"missing_pack_bytes":unavailable,
                "directory_bytes":a.directories.each_ref().map(Vec::len),"leaf_bytes":a.leaves.each_ref().map(Vec::len),
                "resident":maps.resident,"sweeps":sweeps}));
        }
        observed.push(json!({"dense":h.dense,"root_sha256":h.root_sha256,"split_ns":h.split_ns,"opens":opens,
            "representation_only":encoding::transfer(&source)?,
            "pack":pack,"keys":keys,"root":book,"versions":source.documents.len(),"decisions":source.rows.len()}));
        cases.push(prices::Pair {
            trial: h,
            pack,
            root: book,
            keys,
        });
    }
    Ok(
        json!({"schema":"qoredb-goals/verify-columns/v1","verified":true,"qualification":"none",
        "directory_sha256":r.directory_sha256,"files":seen.len(),"histories":observed,
        "device":r.device,"capacity":prices::compare(&cases,baseline)?}),
    )
}

pub(super) fn control(
    cli: &Cli,
    root: &Path,
    raw: &[u8],
    pin: &str,
    bin: &str,
) -> Result<(report::Report, wire::Report, Value)> {
    let r: report::Report = serde_json::from_slice(raw)?;
    require(
        r.schema == report::SCHEMA
            && r.qualification == "none"
            && r.profile == order::PROFILE
            && r.histories.len() == 2,
        "wrong column trial",
    )?;
    pinned(Path::new(required(cli, bin)?), &r.binary_sha256, 256 << 20)?;
    counters::device(&r.device)?;
    let dir = Path::new(required(cli, "directory")?);
    require(dir.symlink_metadata()?.is_dir(), "wrong directory control")?;
    let original = pinned(&dir.join("report.json"), &r.directory_sha256, 4 << 20)?;
    let (old, control, baseline) =
        verified(cli, dir, &original, &r.directory_sha256, "directory-bin")?;
    let mut result = audit(&r, root, &old, &baseline)?;
    result["report_sha256"] = json!(pin);
    result["prior_files"] = control["files"].clone();
    Ok((r, old, result))
}

pub(in crate::order_check) fn run(
    cli: &Cli,
    root: &Path,
    raw: &[u8],
    pin: &str,
) -> Result<ExitCode> {
    let (_, _, result) = control(cli, root, raw, pin, "bin")?;
    if cli.json {
        print_json(&result)?;
    } else {
        println!("Verified split history and temporal column routes · {pin}");
    }
    Ok(ExitCode::SUCCESS)
}
