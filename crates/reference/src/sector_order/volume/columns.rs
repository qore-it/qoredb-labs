//! Compare exact time prefix plus paid routes with a bounded column dictionary.
use super::*;
use order::sector::volume::columns as data;
mod split;

fn sweep(live: &volume::Chain, meter: &Meter, work: Work, width: usize) -> Result<data::Sweep> {
    exercise(meter, work, width, |k, c, s, a| {
        checked(live.point(k, c, s, a))
    })
}

pub(super) fn exercise(
    meter: &Meter,
    work: Work,
    width: usize,
    mut query: impl FnMut(u8, u64, Select, Access) -> Result<volume::Routed>,
) -> Result<data::Sweep> {
    let mut charge = Charge::default();
    let mut docs = Vec::with_capacity(GROUP * SLOTS + 1);
    let access = if width == 512 {
        Access::Sector
    } else {
        Access::Page
    };
    let (mut prior_probes, mut prior_winners, mut cross_links) = (0, 0, 0);
    let before = meter.snapshot()?;
    let start = Instant::now();
    for i in 0..=GROUP * SLOTS {
        let (key, cut, sel) = probe(i, work);
        let answer = query(key, cut, sel, access)?;
        prior_probes += u64::from(answer.prior_probed);
        prior_winners += u64::from(answer.prior_won);
        let a = answer.selection;
        charge.requests += 1;
        charge.visits += a.considered as u64;
        charge.keys += a.key_reads;
        for (dst, n) in charge.data.iter_mut().zip(a.data) {
            *dst += n;
        }
        if let Some(d) = &a.document {
            let segment = |slot: u64| (slot - 1) / (SLOTS as u64);
            let pos = segment(d.id.transaction);
            charge.hits += 1;
            charge.earlier += u64::from(pos < segment(cut));
            if let Some(p) = d.previous {
                let prev = segment(p.transaction);
                charge.linked += u64::from(prev != pos);
                cross_links += u64::from(prev / 4 != pos / 4);
            }
        }
        docs.push(a.document);
    }
    let elapsed_ns = ns(start);
    let after = meter.snapshot()?;
    Ok(data::Sweep {
        work,
        width,
        answers_sha256: sha(&encode(&json!(docs))?),
        elapsed_ns,
        before,
        after,
        charge,
        prior_probes,
        prior_winners,
        cross_links,
    })
}

fn history(old: &History, prior: &Path, dest: &Path, meter: &Meter) -> Result<data::History> {
    let start = Instant::now();
    split::prepare(&prior.join("volume"), dest, &old.root_sha256)?;
    let split_ns = ns(start);
    for i in ["0", "1"] {
        if encode(&Meter::discover(&dest.join(i))?.device())? != encode(&meter.device())? {
            return Err("split changed device".into());
        }
    }
    let chosen = PinSet {
        domain: StoreId(old.source.domain),
        epoch: EPOCH,
        generations: GROUP,
        root_sha256: &old.root_sha256,
    };
    let mut opens = vec![];
    for (adaptive, missing) in [
        (false, [0, 0]),
        (true, [0, 0]),
        (true, [3, 12]),
        (false, [3, 12]),
    ] {
        let start = Instant::now();
        let live = checked(chosen.chain(dest, &missing, adaptive))?;
        let elapsed_ns = ns(start);
        let a = live.alignment().ok_or("no common alignment")?;
        let (minimum, first) = live.summary(0).ok_or("unsupported prefix")?;
        let (_, second) = live.summary(1).ok_or("missing prefix")?;
        let directories = [
            live.directory(0).ok_or("first map")?.to_vec(),
            live.directory(1).ok_or("second map")?.to_vec(),
        ];
        let mut sweeps = vec![];
        for (i, work) in WORK.into_iter().enumerate() {
            let sizes = if (opens.len() + i).is_multiple_of(2) {
                [512, 4096]
            } else {
                [4096, 512]
            };
            for width in sizes {
                let s = sweep(&live, meter, work, width)?;
                let control = old
                    .opens
                    .first()
                    .and_then(|o| o.sweeps.iter().find(|c| c.width == width && c.work == work))
                    .ok_or("missing D053 control")?;
                if s.answers_sha256 != control.answers_sha256 {
                    return Err("cross-volume answer changed".into());
                }
                sweeps.push(s);
            }
        }
        opens.push(data::Open {
            adaptive,
            missing,
            alignment: [a.memory, a.offset, a.read],
            elapsed_ns,
            directories,
            minimum,
            leaves: [first.to_vec(), second.to_vec()],
            sweeps,
        });
    }
    Ok(data::History {
        dense: old.dense,
        root_sha256: old.root_sha256.clone(),
        split_ns,
        opens,
    })
}

pub(crate) fn run(prior: &Path, pin: &str, root: &Path) -> Result<Value> {
    let raw = pinned(&prior.join("report.json"), pin, 4 << 20)?;
    let r: Report = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if r.schema != SCHEMA
        || r.profile != order::PROFILE
        || r.qualification != "none"
        || r.histories.iter().map(|h| h.dense).ne([false, true])
    {
        return Err("wrong directory trial".into());
    }
    mkdir(root)?;
    let meter = Meter::discover(root)?;
    let mut histories = vec![];
    for h in &r.histories {
        let name = if h.dense { "scattered" } else { "sparse" };
        histories.push(
            history(h, &prior.join(name), &root.join(name), &meter)
                .map_err(|e| format!("{name}: {e}"))?,
        );
    }
    let report = data::Report {
        schema: data::SCHEMA.into(),
        profile: order::PROFILE.into(),
        qualification: "none".into(),
        directory_sha256: pin.into(),
        binary_sha256: sha(&std::env::current_exe()
            .and_then(fs::read)
            .map_err(|e| e.to_string())?),
        device: meter.device(),
        histories,
    };
    let bytes = encode(&report)?;
    save(&root.join("report.json"), &bytes)?;
    sync(root)?;
    Ok(
        json!({"schema":data::SCHEMA,"qualification":"none","sha256":sha(&bytes),"histories":report.histories.len()}),
    )
}
