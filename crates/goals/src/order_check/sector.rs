//! Verify the read boundary against the prior scalar history, not the reader's routes.
use super::*;
use history::waves::series::series;
use mount::price::sector::{self as price, Measured};
use order::{sector as data, wave::SHAPES};
use std::{collections::BTreeSet, os::unix::fs::MetadataExt};

mod access;
mod counters;
mod coverage;
mod encoding;
pub(super) mod projection;
pub(super) mod volume;

const CLOCK: std::ops::RangeInclusive<u64> = 1..=600_000_000_000;

fn check_files(dir: &Path, b: &encoding::Expected, files: &mut BTreeSet<(u64, u64)>) -> Result<()> {
    require(
        dir.symlink_metadata()?.is_dir() && fs::read_dir(dir)?.count() == b.packs.len() + 6,
        "sector schedule: wrong directory",
    )?;
    let mut check = |name: String, bytes: &[u8]| -> Result<()> {
        let path = dir.join(name);
        let meta = path.symlink_metadata()?;
        require(
            meta.is_file() && meta.nlink() == 1 && files.insert((meta.dev(), meta.ino())),
            "aliased sector file",
        )?;
        require(
            pinned(&path, &sha256_hex(bytes), 8 << 20)? == bytes,
            "different sector bytes",
        )
    };
    for i in 0..3 {
        check(format!("{i}.root"), &b.root)?;
        check(format!("{i}.keys"), &b.routes)?;
    }
    for (i, pack) in b.packs.iter().enumerate() {
        check(format!("{i}.pack"), pack)?;
    }
    Ok(())
}

fn validate<'a>(
    a: &'a data::Arm,
    b: &encoding::Expected,
    traces: &[access::Trace],
    source: &str,
    n: usize,
    previous: &mut Option<&'a data::Counters>,
) -> Result<Value> {
    require(
        CLOCK.contains(&a.install_ns) && CLOCK.contains(&a.build_ns),
        "sector timing: build",
    )?;
    require(a.root_sha256 == sha256_hex(&b.root), "sector root differs")?;
    require(
        a.acquisitions.len() == 2,
        "sector schedule: missing acquisition",
    )?;
    let mut opens = vec![];
    let len = b.packs[0].len();
    let mut alignment = None;
    for (r, mask) in a.acquisitions.iter().zip([0, 3]) {
        require(
            r.missing == mask && r.passes.len() == 2 * traces.len(),
            "sector schedule: acquisition",
        )?;
        let align = (r.memory, r.offset, r.read);
        require(
            r.memory.is_power_of_two()
                && r.memory <= 4096
                && r.offset.is_power_of_two()
                && r.read.is_power_of_two()
                && r.read <= 512
                && r.read <= r.offset
                && *alignment.get_or_insert(align) == align
                && source == r.source_sha256
                && CLOCK.contains(&r.elapsed_ns),
            "sector acquisition: alignment, source or time",
        )?;
        let mut passes = vec![];
        for (i, t) in traces.iter().enumerate() {
            for j in 0..2 {
                let s = &r.passes[i * 2 + j];
                let width = if (a.k + i + mask as usize + j).is_multiple_of(2) {
                    512
                } else {
                    4096
                };
                require(
                    s.probe == t.probe && s.width == width,
                    "sector schedule: switched sweep",
                )?;
                require(
                    s.requests == t.answers.len()
                        && s.hits == t.answers.iter().flatten().count()
                        && s.answers_sha256 == t.sha,
                    "sector answers differ",
                )?;
                require(
                    s.bill == t.charge(a.k, len, mask, width),
                    "sector bill: wrong read, verification or debt",
                )?;
                require(
                    CLOCK.contains(&s.read_ns) && CLOCK.contains(&s.scrub_ns),
                    "sector timing: sweep",
                )?;
                passes.push(counters::check(s, n, previous)?);
            }
        }
        let read = len * (a.k + 2 - mask.count_ones() as usize) + b.root.len() + b.routes.len();
        opens.push(
            json!({"missing":mask,"recheck_bytes":read,"recheck_ns":r.elapsed_ns,"passes":passes}),
        );
    }
    Ok(
        json!({"shape":a.shape,"k":a.k,"writes":b.writes,"metadata_bytes":b.meta,"root":b.root.len(),
        "routes":b.routes.len(),"pack":len,"retained_bytes":len*(a.k+2)+3*(b.root.len()+b.routes.len()),
        "alignment":alignment,"build_ns":a.build_ns,"install_ns":a.install_ns,"acquisitions":opens}),
    )
}

struct Verified {
    receipt: Value,
    trial: data::Report,
    values: order::value::Report,
    baseline: Value,
}

fn verify(cli: &Cli, root: &Path, raw: &[u8], pin: &str, bin: &str) -> Result<Verified> {
    let r: data::Report = serde_json::from_slice(raw)?;
    require(
        r.schema == data::SCHEMA && r.profile == order::PROFILE && r.qualification == "none",
        "wrong sector experiment",
    )?;
    pinned(Path::new(required(cli, bin)?), &r.binary_sha256, 256 << 20)?;
    counters::device(&r.device)?;
    let prior = Path::new(required(cli, "value")?);
    require(prior.symlink_metadata()?.is_dir(), "not a value trial")?;
    let bytes = pinned(&prior.join("report.json"), &r.value_sha256, 4 << 20)?;
    let v: order::value::Report = serde_json::from_slice(&bytes)?;
    require(
        r.arms.len() == SHAPES.len() * 2
            && v.histories.len() == SHAPES.len()
            && fs::read_dir(root)?.count() == r.arms.len() + 1,
        "sector schedule: incomplete matrix",
    )?;
    let mut prev = None;
    let mut files = BTreeSet::new();
    let mut rows = vec![];
    let mut inputs = vec![];
    for (i, shape) in SHAPES.into_iter().enumerate() {
        let h = &v.histories[i];
        require(h.shape == shape, "sector schedule: value source")?;
        let scalar = series(h.source.domain, shape)?;
        let traces = access::traces(&scalar)?;
        let source = sha256_hex(&serde_json::to_vec(&scalar.rows)?);
        for k in [2, 3] {
            let a = &r.arms[i * 2 + k - 2];
            require(
                a.k == k && a.shape == shape,
                "sector schedule: wrong shape or code",
            )?;
            let b = encoding::build(h.source.domain, k, data::EPOCH, &scalar.rows)?;
            rows.push(validate(
                a,
                &b,
                &traces,
                &source,
                r.device.layers.len(),
                &mut prev,
            )?);
            check_files(&root.join(format!("{shape:?}-{k}")), &b, &mut files)?;
            inputs.push(Measured {
                arm: a,
                pack: b.packs[0].len() as u128,
                root: b.root.len() as u128,
                keys: b.routes.len() as u128,
                versions: scalar.documents.len() as u128,
            });
        }
    }
    let (old, baseline) = value::verified(cli, prior, &v, &r.value_sha256, "value-bin")?;
    let capacity = price::compare(&inputs, &baseline)?;
    let receipt = json!({"schema":"qoredb-goals/verify-sector/v1","verified":true,"qualification":"none",
    "report_sha256":pin,"value_sha256":r.value_sha256,"source_files":old["files"],"files":files.len(),
    "arms":rows,"device":r.device,"capacity":capacity,
    "limitations":[
        "Generated histories and public fixture MAC keys. No policy, deletion, live key custody or power-loss claim.",
        "Times, alignments and counters are reported observations. Block layers include unrelated traffic; do not add them.",
        "Linux read submission and block sectors do not identify flash sensing, controller cache hits or billable I/O.",
        "All reads start from an already selected history after full acquisition. No global absence or paid cross-generation lookup."
    ]});
    Ok(Verified {
        receipt,
        trial: r,
        values: v,
        baseline,
    })
}

pub(super) fn run(cli: &Cli, root: &Path, raw: &[u8], pin: &str) -> Result<ExitCode> {
    let receipt = verify(cli, root, raw, pin, "bin")?.receipt;
    if cli.json {
        print_json(&receipt)?;
    } else {
        println!("Verified sector histories and host read accounting · {pin}");
    }
    Ok(ExitCode::SUCCESS)
}
