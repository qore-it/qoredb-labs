//! Reconstruct each native file from the generated history, not the producer's filter.
use super::*;
use order::{native as data, wave::Shape};
use qoredb_goals::{canonical::digest_of, convergence::native::PLAN};
use std::collections::BTreeSet;

pub(super) mod oracle;

pub(super) const FLAGS: &[&str] = &[
    "plan",
    "prices",
    "upstream",
    "owner",
    "layout",
    "lifecycle",
    "source",
    "bin",
    "work",
    "sha256",
    "out",
];
const LIMIT: u64 = 120_000_000_000;

fn widths(trailer: &[u8]) -> Result<[u8; 8]> {
    let mut left = trailer
        .get(1 + 3 * usize::from(trailer[0])..)
        .ok_or_else(|| bad("lost native lengths"))?;
    let mut result = [0; 8];
    for slot in &mut result {
        require(left.len() >= 3, "incomplete native filter")?;
        *slot = left[0];
        let n = u16::from_be_bytes([left[1], left[2]]) as usize;
        let size = (n * usize::from(*slot)).div_ceil(8);
        left = left
            .get(3 + size..)
            .ok_or_else(|| bad("truncated packed signatures"))?;
    }
    require(left.is_empty(), "unused signature bytes")?;
    Ok(result)
}

fn reconstruct(
    s: &data::Sample,
    base: &[Vec<u8>],
    expected: &oracle::Expected,
    tip: &str,
) -> Result<Vec<u8>> {
    let mut previous = "0".repeat(64);
    let mut bytes = vec![];
    let mut states = vec![json!({"selected":0,"unresolved":0,"recognized_bytes":0})];
    for (g, (record, trailer)) in base.iter().zip(&expected.trailers).enumerate() {
        let mut part = b"Q71R".to_vec();
        part.extend([s.member, s.policy]);
        part.extend((record.len() as u32).to_le_bytes());
        part.extend(previous.as_bytes());
        part.extend(record);
        part.extend(trailer);
        part.extend(sha256_hex(&part).as_bytes());
        require(
            record.len() <= 24576
                && part.len() <= 28672
                && part.len() - record.len() <= 4096
                && part.len() as u64 == s.frames[g]
                && widths(trailer)? == s.widths[g],
            "native length or allocation mismatch",
        )?;
        previous = sha256_hex(&part);
        bytes.extend(part);
        states.push(json!({"selected":g*8,"unresolved":8,"recognized_bytes":bytes.len()}));
    }
    let mut seal = b"Q71S".to_vec();
    seal.extend([s.member, s.policy, 0, 1]);
    seal.extend(previous.as_bytes());
    seal.extend(tip.as_bytes());
    require(
        s.seal == seal.len() as u64 && s.seal <= 2048,
        "missing final native seal",
    )?;
    bytes.extend(seal);
    states.push(json!({"selected":24,"unresolved":0,"recognized_bytes":bytes.len()}));
    require(
        s.recovery == Value::Array(states),
        "native crash coverage or tail changed",
    )?;
    Ok(bytes)
}

fn check_source(cli: &Cli, r: &data::Report) -> Result<()> {
    let dir = Path::new(required(cli, "source")?);
    require(dir.symlink_metadata()?.is_dir(), "expected closed source")?;
    let p: Value = serde_json::from_slice(PLAN)?;
    let input = pinned(
        &dir.join("report.json"),
        p["source_sha256"]
            .as_str()
            .ok_or_else(|| bad("lost D070 pin"))?,
        4 << 20,
    )?;
    let src: order::lifecycle::Report = serde_json::from_slice(&input)?;
    require(
        src.domain == r.domain && r.source_sha256 == p["source_sha256"] && src.samples.len() == 48,
        "wrong native source domain or provenance",
    )?;
    for (i, shape) in [(0, Shape::Guarded), (4, Shape::Reply)] {
        let base = &src.samples[i].base;
        let h = file::oracle::image(r.domain, shape)?;
        require(
            base.case.shape == shape
                && !base.case.pending
                && base
                    .records
                    .iter()
                    .zip(&h.records)
                    .all(|(pin, record)| *pin == sha256_hex(record)),
            "control does not match native history",
        )?;
        pinned(
            &dir.join(format!("wave-{i:03}.json")),
            &base.history.wire_sha256,
            2 << 20,
        )?;
    }
    Ok(())
}

fn inspect(root: &Path, r: &data::Report) -> Result<Value> {
    let mut all = r.samples.iter();
    let mut ids = BTreeSet::new();
    let mut rows = vec![];
    let mut totals = [0u64; 5];
    for shape in data::SHAPES {
        let h = history::waves::expected(r.domain, shape)?;
        let base = file::oracle::image(r.domain, shape)?;
        let tip = h.runs[2].tip["digest"]
            .as_str()
            .ok_or_else(|| bad("missing native tip"))?;
        for mode in data::MODES {
            let result = oracle::expected(&h, mode)?;
            let mut timings = vec![];
            let mut sizes = [0u64; 3];
            let mut packed = [0usize; 3];
            let mut ids_checked = vec![];
            for member in 0..2 {
                let s = all
                    .next()
                    .ok_or_else(|| bad("missing native observation"))?;
                require(
                    (s.shape, s.policy, s.member) == (shape, mode, member),
                    "changed native schedule",
                )?;
                require(
                    s.cuts == h.cuts
                        && s.point_sha256 == base.facts.point_sha256
                        && s.retry_sha256 == base.facts.retry_sha256,
                    "native prefix, point or retry differs",
                )?;
                require(
                    s.probes == result.probes,
                    "changed ranked results or candidate charges",
                )?;
                let bytes = reconstruct(s, &base.records, &result, tip)?;
                let name = format!("{shape:?}-{mode}-{member}.q71");
                file::physical(root, &name, &s.file_sha256, &bytes, &mut ids)?;
                require(
                    [s.prepare_ns, s.open_ns, s.lookup_ns]
                        .iter()
                        .chain(&s.rank_ns)
                        .all(|v| (1..=LIMIT).contains(v)),
                    "unbounded or missing native measurement",
                )?;
                for (i, n) in sizes.iter_mut().enumerate() {
                    *n += s.frames[i];
                    let trailer = &result.trailers[i];
                    packed[i] = trailer.len() - 25 - 3 * usize::from(trailer[0]);
                }
                totals[0] += base.facts.point_queries;
                totals[1] += s.cuts.len() as u64;
                totals[2] += 24;
                for query in s
                    .probes
                    .as_array()
                    .ok_or_else(|| bad("missing probe rows"))?
                {
                    totals[3] += number(query, "queries")?;
                    totals[4] += number(query, "groups")?;
                }
                ids_checked.push(s.file_sha256.clone());
                timings.push(
                    json!({"member":member,"prepare_ns":s.prepare_ns,"open_ns":s.open_ns,
                    "lookup_ns":s.lookup_ns,"rank_ns":s.rank_ns,"widths":s.widths}),
                );
            }
            let excess =
                i128::from(number(&result.probes[3], "groups")?) - i128::from(result.oracle_groups);
            require(
                mode == 16 || excess >= 0,
                "policy beat feasible oracle under the same cap",
            )?;
            rows.push(json!({"shape":shape,"policy":mode,"combined_frames":sizes,"terminal_bytes":272,
                "packed_per_voter":packed,"probes":result.probes,"clairvoyant_groups_1536":result.oracle_groups,
                "groups_minus_oracle_1536":excess,"measurements":timings,"files":ids_checked}));
        }
    }
    require(
        all.next().is_none() && ids.len() == 20,
        "extra native observations",
    )?;
    Ok(
        json!({"files":ids.len(),"acceptance_images":60,"terminal_seals":20,"recovery_cuts":100,
        "points":totals[0],"prefixes":totals[1],"retry_positions":totals[2],"ranked_probes":totals[3],
        "candidate_groups":totals[4],"rows":rows}),
    )
}

pub(super) fn run(cli: &Cli, root: &Path, raw: &[u8], pin: &str) -> Result<ExitCode> {
    let report: data::Report = serde_json::from_slice(raw)?;
    require(
        report.schema == data::SCHEMA
            && report.qualification == "none"
            && report.plan_sha256 == sha256_hex(PLAN)
            && report.samples.len() == 20
            && serde_json::to_vec(&report)? == raw,
        "invalid native report",
    )?;
    pinned(
        Path::new(required(cli, "bin")?),
        &report.binary_sha256,
        256 << 20,
    )?;
    check_source(cli, &report)?;
    let summary = inspect(root, &report)?;
    let space = progress::native_space(cli)?;
    require(
        space["summary"]["admitted"] == true
            && space["synthesis"]["programs"].as_array().is_some_and(|p| {
                p.iter().any(|s| {
                    s["program"] == json!({"root":"native","proof":"fold","terminal":true})
                        && s["safe"] == true
                })
            }),
        "unfunded or unsafe native experiment",
    )?;
    progress::emit(
        cli,
        &json!({"schema":"qoredb-goals/verify-native/v1","verified":true,
        "plan_sha256":report.plan_sha256,"source_sha256":report.source_sha256,"report_sha256":pin,
        "binary_sha256":report.binary_sha256,"domain":report.domain,"space_sha256":digest_of(&space)?,
        "receipt_sha256":space["receipt_sha256"],"model":space["summary"],"summary":summary,
        "hardware_verified":false,"representative":false,"qualification_evidence":false,"deployment_authorized":false,
        "limits":["Closed replay, not a new vote. Ordered inputs and selections come from the pinned D070 v2 comparator.",
        "Timings include local construction or replay only. No evidence of device service, distributed durability or a complete-path deadline.",
        "Signature hits require exact visible text. No filter, query cost prediction or model selects an authoritative prefix."]}),
    )
}
