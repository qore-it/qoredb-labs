//! D063 price inputs over checked D048 outcomes and D047 traffic.
use super::*;
use qoredb_goals::{
    convergence::finite::evidence::{Document, Hop, Inputs, SCHEMA, Window},
    order::wave::Sample as WaveSample,
};
use std::collections::BTreeSet;

mod bounds;
mod expect;
#[cfg(test)]
mod tests;
mod trace;

const REPORT_MAX: u64 = 4 * 1024 * 1024;
const TRACE_MAX: u64 = 2 * 1024 * 1024;

fn hop_total(steps: &[Vec<Hop>]) -> Result<u64> {
    let mut total = 0u64;
    for hop in steps.iter().flatten() {
        let fields = hop
            .request
            .checked_add(hop.response)
            .and_then(|n| n.checked_add(hop.withheld))
            .and_then(|n| n.checked_add(hop.local))
            .ok_or_else(|| bad("hop charge overflow"))?;
        total = total
            .checked_add(fields)
            .ok_or_else(|| bad("hop total overflow"))?;
    }
    Ok(total)
}

fn selected_samples(wave: &order::wave::Report) -> Result<Vec<(usize, &WaveSample)>> {
    let mut selected: Vec<Option<(usize, &WaveSample)>> =
        (0..order::wave::SHAPES.len()).map(|_| None).collect();
    for (index, sample) in wave.samples.iter().enumerate() {
        if sample.case.repeat == 0 && sample.case.path == order::wave::Path::InlineSeal {
            let pos = order::wave::SHAPES
                .iter()
                .position(|shape| *shape == sample.case.shape)
                .ok_or_else(|| bad("unknown wave shape"))?;
            require(selected[pos].is_none(), "duplicate selected wave sample")?;
            selected[pos] = Some((index, sample));
        }
    }
    selected
        .into_iter()
        .map(|entry| entry.ok_or_else(|| bad("missing selected wave sample")))
        .collect()
}

fn confirm_window(
    shape: order::wave::Shape,
    ordinal: usize,
    run: &history::Run,
    record: &[u8],
    expected: &history::waves::Expected,
    sample: &WaveSample,
) -> Result<Window> {
    let step = sample
        .steps
        .get(ordinal)
        .ok_or_else(|| bad("missing wave window metadata"))?;
    let tip = run.tip["digest"]
        .as_str()
        .ok_or_else(|| bad("missing expected tip"))?;
    let delivered = expected
        .delivered
        .get(ordinal)
        .ok_or_else(|| bad("missing expected delivery"))?;
    require(
        step.tip.as_str() == tip
            && step.decisions == run.plan["outcomes"]
            && step.delivered.as_str() == delivered.as_str()
            && step
                .members
                .iter()
                .enumerate()
                .all(|(id, mark)| usize::from(mark.member) == id),
        "changed wave window metadata",
    )?;
    require(
        step.inputs_ns < step.launched_ns
            && step.launched_ns == step.release_ns
            && step.release_ns < step.ack_ns
            && step.ack_ns < step.read_ns
            && step.read_ns < step.flushed_ns
            && step.flushed_ns <= step.end_ns
            && step.end_ns <= sample.abandoned_ns,
        "changed wave step bounds",
    )?;
    let useful = run.useful;
    require(
        useful == file::prices::window_bytes(shape, ordinal)?,
        "useful bytes differ from modeled window",
    )?;
    let probes = number(&run.plan["work"], "probes")?;
    require(
        probes == expect::probes_from_inputs(&run.inputs)?,
        "probe work mismatch",
    )?;
    Ok(Window {
        shape: expect::shape_name(shape).to_owned(),
        ordinal,
        record_sha256: sha256_hex(record),
        record_bytes: record.len() as u64,
        useful_bytes: useful,
        committed: expect::committed_count(run)?,
        probes,
        steps: vec![],
    })
}

pub(crate) fn capture(cli: &Cli) -> Result<Inputs> {
    let file_dir = Path::new(required(cli, "file")?);
    require(
        file_dir.symlink_metadata()?.is_dir(),
        "not a file trial directory",
    )?;
    let pin = required(cli, "file-sha256")?;
    let raw = pinned(&file_dir.join("report.json"), pin, REPORT_MAX)?;
    let (report, summary) = file::verified(cli, file_dir, &raw, "file-bin")?;
    require(
        summary["verified"] == true
            && summary["qualification"] == "none"
            && summary["schema"] == "qoredb-goals/verify-file/v1",
        "invalid file verification summary",
    )?;
    let physical_files = number(&summary, "physical_files")?;
    let gaps = summary
        .get("gaps")
        .ok_or_else(|| bad("missing gap summary"))?;
    let gap_restored = number(gaps, "restored")?;
    let gap_refused = number(gaps, "refused")?;
    let (restored, refused) = expect::gap_counts();
    require(
        physical_files == expect::expected_physical_files()?
            && gap_restored == restored
            && gap_refused == refused,
        "changed recovery summary",
    )?;
    let local_best_ns = expect::local_best(&report)?;

    let wave_dir = Path::new(required(cli, "wave")?);
    require(
        wave_dir.symlink_metadata()?.is_dir(),
        "not a wave directory",
    )?;
    let wave_raw = pinned(
        &wave_dir.join("report.json"),
        &report.wave_sha256,
        REPORT_MAX,
    )?;
    let wave: order::wave::Report = serde_json::from_slice(&wave_raw)?;
    require(
        wave.schema == order::wave::SCHEMA
            && wave.profile == order::PROFILE
            && wave.qualification == "none"
            && wave.domain == report.domain,
        "invalid wave study or changed domain",
    )?;
    require(
        sha256_hex(&raw) == pin && sha256_hex(&wave_raw) == report.wave_sha256,
        "evidence digest changed",
    )?;
    let selected = selected_samples(&wave)?;
    let cfg = expect::config(report.domain);
    let mut volumes: [Option<Value>; 2] = [None, None];
    let mut windows = Vec::new();
    for (pos, shape) in order::wave::SHAPES.into_iter().enumerate() {
        let (index, sample) = selected[pos];
        let case = order::wave::Case {
            repeat: 0,
            path: order::wave::Path::InlineSeal,
            shape,
        };
        require(sample.case == case, "changed selected wave case")?;
        let expected = history::waves::expected(report.domain, shape)?;
        let image = file::oracle::image(report.domain, shape)?;
        let count = expect::window_count(shape);
        require(
            expected.runs.len() >= count
                && expected.cuts.len() > count * order::wave::WIDTH
                && image.records.len() == count
                && sample.steps.len() == count,
            "incomplete selected history",
        )?;
        let bytes = image.records.concat();
        require(
            image.facts.file_sha256 == sha256_hex(&bytes)
                && image.facts.bytes == bytes.len() as u64
                && image.facts.cuts.len() == count * order::wave::WIDTH + 1
                && image.facts.cuts == expected.cuts[..=count * order::wave::WIDTH],
            "changed indexed record facts",
        )?;
        require(
            sample.cuts == expected.cuts[..=count * order::wave::WIDTH]
                && sample.reopened_head.as_str()
                    == expected.runs[count - 1].tip["digest"]
                        .as_str()
                        .ok_or_else(|| bad("missing reopened tip"))?,
            "wrong published cuts or reopened tip",
        )?;
        let trace_raw = pinned(
            &wave_dir.join(format!("wave-{index:03}.json")),
            &sample.wire_sha256,
            TRACE_MAX,
        )?;
        let trace: Vec<Exchange> = serde_json::from_slice(&trace_raw)?;
        let charges = wire::waves::audit(&trace, sample, &expected, &cfg, &mut volumes)?;
        let hops = trace::hops(&trace, sample, &expected, shape, &cfg)?;
        require(
            hops.len() == count && hop_total(&hops)? == charges.bytes,
            "unaccounted framed packets",
        )?;
        let mut shape_useful = 0u64;
        for ordinal in 0..count {
            let run = &expected.runs[ordinal];
            let mut window = confirm_window(
                shape,
                ordinal,
                run,
                &image.records[ordinal],
                &expected,
                sample,
            )?;
            shape_useful = shape_useful
                .checked_add(window.useful_bytes)
                .ok_or_else(|| bad("useful byte overflow"))?;
            window.steps = hops
                .get(ordinal)
                .ok_or_else(|| bad("missing window hops"))?
                .clone();
            let bounds = bounds::window_bounds(shape, &expected, &cfg, ordinal)?;
            bounds::check_hops(&window.steps, &bounds)?;
            windows.push(window);
        }
        require(
            shape_useful == image.useful,
            "changed shape useful byte total",
        )?;
    }
    require(
        windows.len() == expect::total_windows(),
        "wrong finite window count",
    )?;
    Ok(Inputs {
        schema: SCHEMA.to_owned(),
        qualification_evidence: false,
        file_sha256: pin.to_owned(),
        wave_sha256: report.wave_sha256.clone(),
        file_binary_sha256: report.binary_sha256.clone(),
        wave_binary_sha256: wave.binary_sha256.clone(),
        domain: report.domain,
        physical_files,
        gap_restored,
        gap_refused,
        local_best_ns,
        windows,
    })
}

pub(crate) fn reconstruct(inputs: &Inputs) -> Result<Vec<Vec<Document>>> {
    require(inputs.schema == SCHEMA, "wrong finite input schema")?;
    require(
        !inputs.qualification_evidence,
        "qualification evidence is not available",
    )?;
    require(
        is_sha256(&inputs.file_sha256)
            && is_sha256(&inputs.wave_sha256)
            && is_sha256(&inputs.file_binary_sha256)
            && is_sha256(&inputs.wave_binary_sha256),
        "invalid evidence digest",
    )?;
    let (restored, refused) = expect::gap_counts();
    require(
        inputs.physical_files == expect::expected_physical_files()?
            && inputs.gap_restored == restored
            && inputs.gap_refused == refused,
        "changed recovery summary",
    )?;
    require(
        (1..=expect::LIMIT).contains(&inputs.local_best_ns),
        "invalid local service clock",
    )?;
    require(
        inputs.windows.len() == expect::total_windows(),
        "wrong finite window count",
    )?;
    let cfg = expect::config(inputs.domain);
    let mut result = Vec::with_capacity(inputs.windows.len());
    let mut index = 0usize;
    for shape in order::wave::SHAPES {
        let expected = history::waves::expected(inputs.domain, shape)?;
        let image = file::oracle::image(inputs.domain, shape)?;
        let count = expect::window_count(shape);
        require(
            expected.runs.len() >= count && image.records.len() == count,
            "incomplete expected history",
        )?;
        let mut keys = BTreeSet::new();
        let mut shape_total = 0u64;
        for ordinal in 0..count {
            let window = inputs
                .windows
                .get(index)
                .ok_or_else(|| bad("missing finite window"))?;
            index += 1;
            require(
                window.shape.as_str() == expect::shape_name(shape) && window.ordinal == ordinal,
                "wrong finite shape order",
            )?;
            let record = &image.records[ordinal];
            require(
                window.record_sha256 == sha256_hex(record)
                    && window.record_bytes == record.len() as u64,
                "changed record digest",
            )?;
            let run = &expected.runs[ordinal];
            let useful = run.useful;
            require(
                window.useful_bytes == useful
                    && useful == file::prices::window_bytes(shape, ordinal)?,
                "changed useful bytes",
            )?;
            let probes = expect::probes_from_inputs(&run.inputs)?;
            require(
                window.probes == probes && probes == number(&run.plan["work"], "probes")?,
                "changed probe work",
            )?;
            let committed = expect::committed_count(run)?;
            require(window.committed == committed, "changed committed outcomes")?;
            let bounds = bounds::window_bounds(shape, &expected, &cfg, ordinal)?;
            bounds::check_hops(&window.steps, &bounds)?;
            let (documents, total) = expect::documents(run, ordinal)?;
            require(total == useful, "committed document text total changed")?;
            for document in &documents {
                require(
                    keys.insert(document.key),
                    "duplicate committed key in shape",
                )?;
            }
            shape_total = shape_total
                .checked_add(total)
                .ok_or_else(|| bad("document text overflow"))?;
            result.push(documents);
        }
        require(shape_total == image.useful, "shape text total changed")?;
    }
    require(index == inputs.windows.len(), "extra finite windows")?;
    Ok(result)
}
