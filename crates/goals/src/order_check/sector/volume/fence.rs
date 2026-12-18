//! Compare both read paths with D054's independently reconstructed answers.
use super::*;
use report::{Fault, Probe};
use wire::{columns as prior, fence as report};

pub(super) fn immutable(dir: &Path) -> Result<()> {
    for i in ["0", "1"] {
        let volume = dir.join(i);
        for path in [dir, &volume] {
            let m = path.symlink_metadata()?;
            require(
                m.is_dir() && m.mode() & 0o022 == 0,
                "fence immutable: directory",
            )?;
        }
        for file in fs::read_dir(&volume)? {
            let m = file?.path().symlink_metadata()?;
            require(
                m.is_file() && m.nlink() == 1 && m.mode() & 0o222 == 0,
                "fence immutable: holder",
            )?;
        }
    }
    Ok(())
}

fn sweep<'a>(
    s: &'a prior::Sweep,
    control: &prior::Sweep,
    n: usize,
    previous: &mut Option<&'a data::Counters>,
) -> Result<Value> {
    require(
        s.work == control.work
            && s.width == control.width
            && s.answers_sha256 == control.answers_sha256
            && s.charge == control.charge
            && s.prior_probes == control.prior_probes
            && s.prior_winners == control.prior_winners
            && s.cross_links == control.cross_links,
        "fence sweep: changed answer, route or role bill",
    )?;
    require(CLOCK.contains(&s.elapsed_ns), "fence timing: sweep")?;
    if let Some(before) = previous {
        counters::compare(before, &s.before, n, 0, 0)?;
    }
    let calls = s.charge.keys + s.charge.data.iter().sum::<u64>();
    let bytes = calls * s.width as u64;
    counters::compare(&s.before, &s.after, n, bytes, calls)?;
    *previous = Some(&s.after);
    let layers = s
        .before
        .layers
        .iter()
        .zip(&s.after.layers)
        .map(|(b, a)| 512 * (a.sectors - b.sectors))
        .collect::<Vec<_>>();
    Ok(
        json!({"elapsed_ns":s.elapsed_ns,"requested_bytes":bytes,"task_bytes":s.after.task_bytes-s.before.task_bytes,"layers":layers}),
    )
}

fn open<'a>(
    a: &'a report::Open,
    b: &prior::Open,
    dense: bool,
    n: usize,
    prev: &mut Option<&'a data::Counters>,
) -> Result<Value> {
    let missing = b
        .missing
        .iter()
        .map(|m| m.count_ones() as usize)
        .sum::<usize>();
    require(
        a.adaptive == b.adaptive
            && a.missing == b.missing
            && a.pairs.len() == b.sweeps.len()
            && a.watches == 16 - missing,
        "fence schedule: acquisition",
    )?;
    require(
        CLOCK.contains(&a.walk_ns) && CLOCK.contains(&a.owner_ns),
        "fence timing: acquisition",
    )?;
    let mut pairs = vec![];
    for (i, (p, s)) in a.pairs.iter().zip(&b.sweeps).enumerate() {
        require(
            p.owner_first == (i + usize::from(dense)).is_multiple_of(2),
            "fence schedule: pair order",
        )?;
        let (walk, fenced) = if p.owner_first {
            let first = sweep(&p.fenced, s, n, prev)?;
            (sweep(&p.walk, s, n, prev)?, first)
        } else {
            (sweep(&p.walk, s, n, prev)?, sweep(&p.fenced, s, n, prev)?)
        };
        require(
            p.observations == 2 * s.charge.requests,
            "fence observation count",
        )?;
        pairs.push(json!({"work":s.work,"width":s.width,"owner_first":p.owner_first,"walk":walk,"fenced":fenced,
            "requests":s.charge.requests,"hits":s.charge.hits,"walk_checks":2*(12-missing) as u64*s.charge.requests,
            "observations":p.observations,"answers_sha256":s.answers_sha256}));
    }
    Ok(
        json!({"adaptive":a.adaptive,"missing":a.missing,"watches":a.watches,"owner_ns":a.owner_ns,"walk_ns":a.walk_ns,"pairs":pairs}),
    )
}

fn incident(
    v: &report::Incident,
    kind: Fault,
    answer: &Probe,
    pack: &str,
    corrupt: &str,
    recheck: u64,
) -> Result<Value> {
    use Fault::*;
    let refusal = |what: &str| Probe::Refusal(what.into(), what.into());
    let stale = refusal("Stale");
    let down = refusal("Unavailable");
    let (status, during, after) = match kind {
        WatchLoss => ("refused", &down, &down),
        Interrupted => ("interrupted", &stale, &down),
        BadRenewal => ("Corrupt", &stale, &down),
        Sibling => ("Stale", &stale, &down),
        Renew => ("renewed", &stale, answer),
        Revoke => ("rotated", &stale, answer),
        _ => ("refused", &stale, &stale),
    };
    let changed = match kind {
        Move | Unlink => "",
        Overwrite | BadRenewal => corrupt,
        _ => pack,
    };
    let timed = |ns: u64, active: bool| if active { CLOCK.contains(&ns) } else { ns == 0 };
    require(
        v.fault == kind
            && &v.before == answer
            && &v.during == during
            && &v.after == after
            && v.stale == stale
            && &v.restored == answer
            && v.changed_sha256 == changed
            && v.status == status
            && v.checked_bytes == if kind == Renew { recheck } else { 0 }
            && timed(
                v.withdrawn_ns,
                matches!(kind, Interrupted | Renew | BadRenewal | Sibling | Revoke),
            )
            && timed(v.renewal_ns, matches!(kind, Renew | BadRenewal | Sibling))
            && CLOCK.contains(&v.restart_ns),
        "fence incident: wrong refusal, stale grant, binding, timing or renewal",
    )?;
    Ok(
        json!({"fault":kind,"status":status,"checked_bytes":v.checked_bytes,"withdrawn_ns":v.withdrawn_ns,
        "renewal_ns":v.renewal_ns,"restart_ns":v.restart_ns,"restart_bytes":2*recheck}),
    )
}

pub(super) fn witness(s: &Series) -> Result<Probe> {
    let matching = s
        .documents
        .iter()
        .filter(|d| d["id"]["transaction"] == 1)
        .collect::<Vec<_>>();
    let value = matching
        .iter()
        .find(|d| d["key"] == 0)
        .ok_or_else(|| bad("missing initial key"))?;
    require(
        matching.iter().all(|d| d["key"] != 99),
        "witness is not absent",
    )?;
    Ok(Probe::Answers(sha256_hex(&serde_json::to_vec(&json!([
        null, value
    ]))?)))
}

fn check(
    root: &Path,
    r: &report::Report,
    column: &prior::Report,
    directory: &wire::Report,
) -> Result<(Vec<Value>, usize)> {
    inventory(root, 3)?;
    let mut seen = BTreeSet::new();
    let mut prev = None;
    let mut histories = vec![];
    for (i, h) in r.histories.iter().enumerate() {
        let old = &column.histories[i];
        require(
            h.dense == old.dense
                && h.root_sha256 == old.root_sha256
                && h.copies == 22
                && h.cloned <= h.copies,
            "fence source",
        )?;
        require(CLOCK.contains(&h.prepare_ns), "fence timing: prepare")?;
        require(h.opens.len() == old.opens.len(), "fence schedule: opens")?;
        let mut opens = vec![];
        for (a, b) in h.opens.iter().zip(&old.opens) {
            opens.push(open(a, b, h.dense, r.device.layers.len(), &mut prev)?);
        }
        let dir = root.join(if h.dense { "scattered" } else { "sparse" });
        immutable(&dir)?;
        let domain = directory.histories[i].source.domain;
        let s = irregular(domain, h.dense)?;
        let parts = encoding::sequence(domain, 3, wire::EPOCH, &s.rows)?;
        let [pack, keys, book] = columns::check_halves(&dir, &parts, &mut seen)?;
        let recheck = (5 * pack + keys + book) as u64;
        let mut target = parts[4..]
            .iter()
            .flat_map(|p| p.packs[4].iter().copied())
            .collect::<Vec<_>>();
        let clean = sha256_hex(&target);
        target[0] ^= 1;
        let bad_hash = sha256_hex(&target);
        let answer = witness(&s)?;
        require(
            h.incidents.len() == report::FAULTS.len(),
            "fence incident count",
        )?;
        let mut incidents = vec![];
        for (event, expected) in h.incidents.iter().zip(report::FAULTS) {
            incidents.push(incident(
                event, expected, &answer, &clean, &bad_hash, recheck,
            )?);
        }
        histories.push(
            json!({"dense":h.dense,"copies":h.copies,"cloned":h.cloned,"prepare_ns":h.prepare_ns,
            "opens":opens,"incidents":incidents,"verified_volume_bytes":recheck}),
        );
    }
    Ok((histories, seen.len()))
}

pub(super) struct Control {
    pub trial: report::Report,
    pub directory: wire::Report,
    pub columns: Value,
    pub receipt: Value,
}

pub(super) fn control(cli: &Cli, root: &Path, raw: &[u8], pin: &str, bin: &str) -> Result<Control> {
    let r: report::Report = serde_json::from_slice(raw)?;
    require(
        r.schema == report::SCHEMA
            && r.profile == order::PROFILE
            && r.qualification == "none"
            && r.histories.len() == 2,
        "wrong fence trial",
    )?;
    require(
        [
            r.limits.files,
            r.limits.instances,
            r.limits.queue,
            r.limits.watches,
        ]
        .iter()
        .all(|&v| v > 0),
        "fence limits",
    )?;
    counters::device(&r.device)?;
    pinned(Path::new(required(cli, bin)?), &r.binary_sha256, 256 << 20)?;
    let dir = Path::new(required(cli, "columns")?);
    require(dir.symlink_metadata()?.is_dir(), "missing columns")?;
    let prior = pinned(&dir.join("report.json"), &r.columns_sha256, 4 << 20)?;
    let (column, directory, receipt) =
        columns::control(cli, dir, &prior, &r.columns_sha256, "columns-bin")?;
    let (histories, files) = check(root, &r, &column, &directory)?;
    let capacity = cost::fence::compare(&receipt, &r.limits)?;
    let out = json!({"schema":"qoredb-goals/verify-fence/v1","verified":true,"qualification":"none",
    "report_sha256":pin,"columns_sha256":r.columns_sha256,"files":files,"histories":histories,
    "limits":r.limits,"device":r.device,"capacity":capacity,
    "limitations":[
        "Local exclusive custodian, read-only XFS files. Notification readiness is not permission, durable evidence or proof against unmediated writers.",
        "Signal loss and interrupted switches retire the owner; this is not a power cut. Counters, clone counts, incident observations and machine limits are not independently attested.",
        "No distributed fencing, independent placement or grouping claim. No audit waiver or product promotion."
    ]});
    Ok(Control {
        trial: r,
        directory,
        columns: receipt,
        receipt: out,
    })
}

pub(in crate::order_check) fn run(
    cli: &Cli,
    root: &Path,
    raw: &[u8],
    pin: &str,
) -> Result<ExitCode> {
    let out = control(cli, root, raw, pin, "bin")?.receipt;
    if cli.json {
        print_json(&out)?;
    } else {
        println!("Verified guarded local owner study · {pin}");
    }
    Ok(ExitCode::SUCCESS)
}
