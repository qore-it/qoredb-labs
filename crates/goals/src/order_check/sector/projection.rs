//! Check a factorized in-memory routing view without trusting the subject's period.
use super::*;
use data::projection::{Index, Report, SCHEMA};
use history::waves::series::Series;
mod admission;

fn expected(s: &Series, root: &[u8]) -> Result<(bool, Vec<u8>)> {
    let mut widths = vec![];
    let mut keys = vec![];
    let mut times = vec![];
    for (input, outcome) in &s.rows {
        let committed = outcome["verdict"] == "Committed";
        let writes = input["writes"]
            .as_array()
            .ok_or_else(|| bad("missing row values"))?;
        widths.push(writes.len() as u8 + 8 * u8::from(committed));
        if committed {
            for w in writes {
                keys.push(number(w, "key")? as u8);
                times.push(
                    w["time"]
                        .as_i64()
                        .ok_or_else(|| bad("missing route time"))?,
                );
            }
        }
    }
    let positions = widths.len();
    require(
        !times.is_empty() && times.len() == s.documents.len(),
        "incomplete route timeline",
    )?;
    for periods in (2..=positions / 2).rev() {
        if !positions.is_multiple_of(2 * periods) || !keys.len().is_multiple_of(periods) {
            continue;
        }
        let step = positions / periods;
        let stride = keys.len() / periods;
        if widths[step..] != widths[..positions - step]
            || keys[stride..] != keys[..keys.len() - stride]
            || times
                .chunks(stride)
                .any(|block| block.iter().any(|&v| v != block[0]))
        {
            continue;
        }
        let min = *times.iter().min().ok_or_else(|| bad("empty timeline"))?;
        let max = *times.iter().max().ok_or_else(|| bad("empty timeline"))?;
        let mut bits = 0;
        while (1i64 << bits) <= max - min {
            bits += 1;
        }
        let mut bytes = root[..73].to_vec();
        bytes.extend((step as u16).to_le_bytes());
        bytes.extend((min as i32).to_le_bytes());
        bytes.push(bits as u8);
        for pair in widths[..step].as_chunks::<2>().0 {
            bytes.push(pair[0] + 16 * pair[1]);
        }
        bytes.extend(&keys[..stride]);
        let mut buf = 0u64;
        let mut left = 0;
        for &t in times.iter().step_by(stride) {
            buf |= ((t - min) as u64) << left;
            left += bits;
            while left >= 8 {
                bytes.push(buf as u8);
                left -= 8;
                buf >>= 8;
            }
        }
        if left != 0 {
            bytes.push(buf as u8);
        }
        if bytes.len() < root.len() {
            return Ok((true, bytes));
        }
    }
    Ok((false, root.to_vec()))
}

fn validate<'a>(
    new: &'a Index,
    old: &data::Acquisition,
    arm: &data::Arm,
    expected: &(bool, Vec<u8>),
    layers: usize,
    previous: &mut Option<&'a data::Counters>,
) -> Result<Value> {
    require(
        new.shape == arm.shape
            && new.k == arm.k
            && new.root_sha256 == arm.root_sha256
            && new.missing == old.missing
            && new.passes.len() == old.passes.len(),
        "route schedule: open",
    )?;
    require(
        new.folded == expected.0 && new.description == expected.1,
        "route projection bytes differ",
    )?;
    let [memory, offset, read] = new.alignment;
    require(
        CLOCK.contains(&new.elapsed_ns)
            && memory.is_power_of_two()
            && memory <= 4096
            && offset.is_power_of_two()
            && read.is_power_of_two()
            && read <= 512
            && read <= offset,
        "route acquisition",
    )?;
    let mut passes = vec![];
    for (s, control) in new.passes.iter().zip(&old.passes) {
        require(
            s.width == control.width && s.probe == control.probe,
            "route schedule: probe",
        )?;
        require(
            s.requests == control.requests
                && s.hits == control.hits
                && s.answers_sha256 == control.answers_sha256,
            "route answers",
        )?;
        require(
            s.data == control.bill.data
                && s.routes == if new.folded { 0 } else { control.bill.routes },
            "route charge",
        )?;
        require(CLOCK.contains(&s.read_ns), "route timing")?;
        if let Some(prev) = previous {
            counters::compare(prev, &s.before, layers, 0, 0)?;
        }
        let calls = s.data.iter().sum::<u64>() + s.routes;
        let bytes = calls * s.width as u64;
        counters::compare(&s.before, &s.after, layers, bytes, calls)?;
        *previous = Some(&s.after);
        let stack = s
            .after
            .layers
            .iter()
            .zip(&s.before.layers)
            .map(|(a, b)| 512 * (a.sectors - b.sectors))
            .collect::<Vec<_>>();
        passes.push(json!({"mode":s.probe,"width":s.width,"requests":s.requests,"hits":s.hits,
            "routes":s.routes,"reads":calls,"requested_bytes":bytes,"before_bytes":bytes+(control.bill.routes-s.routes)*s.width as u64,
            "before_ns":control.read_ns,"read_ns":s.read_ns,"task_bytes":s.after.task_bytes-s.before.task_bytes,
            "layer_bytes":stack}));
    }
    Ok(
        json!({"shape":new.shape,"k":new.k,"missing":new.missing,"folded":new.folded,
        "bytes":new.description.len(),"description_sha256":sha256_hex(&new.description),
        "alignment":new.alignment,"before_ns":old.elapsed_ns,"open_ns":new.elapsed_ns,"passes":passes}),
    )
}

fn audit(r: &Report, old: &Verified) -> Result<Value> {
    let mut descriptions = vec![];
    let mut inputs = vec![];
    let mut seen = None;
    let mut forecasts = vec![];
    let original = old.receipt["capacity"]["rows"]
        .as_array()
        .ok_or_else(|| bad("missing prior prices"))?;
    for (i, shape) in SHAPES.into_iter().enumerate() {
        let h = &old.values.histories[i];
        let s = series(h.source.domain, shape)?;
        let traces = access::traces(&s)?;
        for k in [2, 3] {
            let idx = i * 2 + k - 2;
            let a = &old.trial.arms[idx];
            let b = encoding::build(h.source.domain, k, data::EPOCH, &s.rows)?;
            let descriptor = expected(&s, &b.root)?;
            for (j, open) in a.acquisitions.iter().enumerate() {
                let new = &r.indexes[idx * 2 + j];
                descriptions.push(validate(
                    new,
                    open,
                    a,
                    &descriptor,
                    r.device.layers.len(),
                    &mut seen,
                )?);
            }
            let spec = Measured {
                arm: a,
                root: b.root.len() as u128,
                pack: b.packs[0].len() as u128,
                keys: b.routes.len() as u128,
                versions: s.documents.len() as u128,
            };
            for placement in original
                .iter()
                .filter(|v| v["shape"] == json!(shape) && v["k"] == k)
            {
                let generations = number(placement, "generations")?;
                let sites = number(placement, "n")?;
                let mut modes = vec![];
                for t in &traces {
                    let mut stats = coverage::bounds(
                        t,
                        b.writes,
                        k,
                        generations,
                        b.routes.len() as u64,
                        sites,
                        s.documents.len(),
                    )?;
                    let control = placement["passes"]
                        .as_array()
                        .and_then(|p| {
                            p.iter()
                                .find(|p| p["mode"] == json!(t.probe) && p["width"] == 512)
                        })
                        .ok_or_else(|| bad("route control"))?;
                    let pool = number(&control["separate"], "pool")?;
                    stats["mode"] = json!(t.probe);
                    stats["selected_pool_floor"] =
                        json!(pool.saturating_sub(number(&stats, "selected_ceiling_bps")?));
                    stats["balanced_rotating_pool_floor"] = json!(
                        pool.saturating_sub(number(&stats, "balanced_rotating_ceiling_bps")?)
                    );
                    modes.push(stats);
                }
                forecasts.push(
                    json!({"shape":shape,"k":k,"n":sites,"pb":placement["pb"],"modes":modes}),
                );
            }
            inputs.push(spec);
        }
    }
    let prices = price::project(&inputs, &old.baseline, &r.indexes)?;
    let rows = prices["rows"]
        .as_array()
        .ok_or_else(|| bad("no route prices"))?;
    require(
        rows.len() == original.len() && forecasts.len() == rows.len(),
        "missing route price",
    )?;
    for (row, prior) in rows.iter().zip(original) {
        for key in [
            "n",
            "shape",
            "k",
            "pb",
            "inventory",
            "restore_bps",
            "restore_io_bps",
            "ingress_bps",
            "audit_bps",
            "reload_guarded_bytes",
        ] {
            require(row[key] == prior[key], "changed non-route cost")?;
        }
        for j in 0..8 {
            require(
                row["passes"][j]["original"] == prior["passes"][j]["separate"],
                "changed reference price",
            )?;
        }
    }
    let intersections = admission::common(rows)?;
    Ok(
        json!({"schema":"qoredb-goals/verify-routes/v1","qualification":"none","verified":true,
        "sector_sha256":r.sector_sha256,"sector_files":old.receipt["files"],"source_files":old.receipt["source_files"],
        "indexes":descriptions,"device":r.device,"opportunity":forecasts,"capacity":prices,"intersections":intersections,
        "limits":[
            "Cycle successful selections, assigning each independently to a uniform generation. Charge no credit to the actual reader.",
            "Theoretical 512 B credit ceilings ignore record costs. The rotating alternative assumes all three key copies and balanced survival of data; it is not the measured path.",
            "Only the generated recurring layout was observed. Full route files, all replicas, audit and restart remain mandatory. No cross-generation resolution."
        ]}),
    )
}

pub(super) fn verified(
    cli: &Cli,
    root: &Path,
    raw: &[u8],
    pin: &str,
    bin: &str,
) -> Result<(Value, Value)> {
    let r: Report = serde_json::from_slice(raw)?;
    require(
        r.schema == SCHEMA
            && r.qualification == "none"
            && r.profile == order::PROFILE
            && fs::read_dir(root)?.count() == 1
            && r.indexes.len() == 16,
        "wrong route experiment",
    )?;
    pinned(Path::new(required(cli, bin)?), &r.binary_sha256, 256 << 20)?;
    counters::device(&r.device)?;
    let parent = Path::new(required(cli, "sector")?);
    require(
        parent.symlink_metadata()?.is_dir(),
        "wrong sector directory",
    )?;
    let evidence = pinned(&parent.join("report.json"), &r.sector_sha256, 4 << 20)?;
    let prior = verify(cli, parent, &evidence, &r.sector_sha256, "sector-bin")?;
    let mut out = audit(&r, &prior)?;
    out["ordering"] = admission::ordering(cli, &prior.baseline)?;
    out["report_sha256"] = json!(pin);
    Ok((out, prior.baseline))
}

pub(in crate::order_check) fn run(
    cli: &Cli,
    root: &Path,
    raw: &[u8],
    pin: &str,
) -> Result<ExitCode> {
    let (out, _) = verified(cli, root, raw, pin, "bin")?;
    if cli.json {
        print_json(&out)?;
    } else {
        println!("Verified 16 checked routing views · {pin}");
    }
    Ok(ExitCode::SUCCESS)
}
