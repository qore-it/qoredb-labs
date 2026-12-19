//! Time publication on one history, including the work still owed after each reply.
use crate::{Result, encode, late_order::net::Link, mkdir, ns, save, sha, write};
use qoredb::{
    handoff::branches::Select,
    quorum::{
        Answer, CutMode, Leader, Mode, Network, Read, Replica, Snapshot, Transaction, WavePath,
    },
};
use qoredb_goals::order::{
    self, Study,
    wave::{self, Case, Mark, Path as Schedule, Report, Sample, Shape, Step, Totals, WIDTH},
};
use qoredb_reference::{backup, checked, local::Local, view};
use serde_json::{Value, json};
use std::{fs, os::unix::fs::MetadataExt, path::Path, time::Instant};

pub(crate) fn observe(clock: Instant, member: u8, trace: &WavePath, abandoned: bool) -> wave::Copy {
    let at = |i: Instant| i.duration_since(clock).as_nanos() as u64;
    let interval = |(a, b)| [at(a), at(b)];
    wave::Copy {
        member,
        catalog: trace.catalog.clone(),
        pin: json!(trace.pin),
        fork: interval(trace.copy),
        build: interval(trace.build),
        install: interval(trace.install),
        verify: interval(trace.verify),
        ready: at(trace.ready),
        file_bytes: trace.copied_file_bytes,
        installed_file_bytes: trace.installed_file_bytes,
        reflink: trace.reflink,
        validated: trace.validated,
        staged_positions: trace.staged.positions,
        owner_commits: trace.staged.owner_commits,
        catalog_commits: trace.staged.catalog_commits,
        peak_bytes: trace.staged.peak_bytes,
        abandoned,
    }
}

pub(crate) fn group<N: Network>(
    l: &Leader<N>,
    shape: Shape,
    index: usize,
    pending: bool,
) -> Result<Vec<Transaction>> {
    let mut result = Vec::new();
    let mut submitted = Vec::new().into_iter();
    for j in 0..WIDTH {
        let i = (index * WIDTH + j) as u8;
        let id = 100 + u64::from(i);
        let mut t = if pending && index > 0 && shape == Shape::Reply && j > 0 {
            if j == 1 {
                let ids = (id..id + 7).collect::<Vec<_>>();
                submitted = checked(l.begin_group(0, 0, &ids))?.into_iter();
            }
            submitted
                .next()
                .filter(|t| t.id() == id)
                .ok_or("changed pending membership")?
        } else {
            checked(l.begin(0, 0, id))?
        };
        let mut choice = None;
        if index > 0 && shape == Shape::Reply && j == 0 {
            let p = checked(l.point(&mut t, 2 * (i - 8), Select::Latest))?;
            let d = p.document.ok_or("missing predecessor")?;
            choice = Some(d.edit.text().ok_or("no caller choice")?.to_owned());
        }
        if index > 0 && shape == Shape::Guarded {
            match j {
                0 => {
                    if !checked(l.range(&mut t, 0, 2, Select::Latest))?
                        .items
                        .is_empty()
                    {
                        return Err("nonempty base".into());
                    }
                }
                1 => {
                    checked(t.insert(2, 10, &order::payload(i, 2, 472)))?;
                    result.push(t);
                    continue;
                }
                2 => {
                    if checked(l.point(&mut t, 0, Select::Effective(1)))?
                        .document
                        .is_some()
                    {
                        return Err("wrong effective cut".into());
                    }
                    result.push(t);
                    continue;
                }
                _ => {}
            }
        }
        for key in [2 * i, 2 * i + 1, 128 + 2 * i, 129 + 2 * i] {
            let body = choice.take().unwrap_or_else(|| order::payload(i, key, 472));
            checked(t.put(key, 10, &body))?;
        }
        result.push(t);
    }
    Ok(result)
}

pub(crate) fn cuts<N: Network>(l: &Leader<N>) -> Result<(Vec<String>, String)> {
    let mut results = vec![];
    let mut views = vec![];
    for slot in 0..=l.head().slot {
        let v = view(l, 0, 0, Some(slot))?;
        let Answer::Feed(p) = checked(l.read(0, Read::Feed(v.clone(), None, 32)))? else {
            return Err("no feed".into());
        };
        if p.view != v || p.next.is_some() {
            return Err("wrong prefix".into());
        }
        results.push(sha(&encode(&p.items)?));
        views.push(v);
    }
    Ok((results, sha(&encode(&views)?)))
}

pub(crate) fn retry<N: Network>(
    l: &mut Leader<N>,
    groups: &[Vec<Transaction>],
    steps: &[Step],
) -> Result<Value> {
    let head = l.head().clone();
    let mut retries = vec![];
    for (g, step) in steps.iter().enumerate() {
        let mut batch = vec![];
        for chunk in groups[g].chunks(4) {
            let retried = checked(l.certify(Mode::Ordered, chunk))?;
            if retried.reused != [true; 4] || *l.head() != head {
                return Err("duplicate decision".into());
            }
            batch.extend(retried.outcomes);
        }
        if json!(batch) != step.decisions {
            return Err("changed decisions".into());
        }
        retries.push(batch);
    }
    Ok(json!(retries))
}

pub(crate) fn mark<N: Network>(
    n: &Replica,
    member: u8,
    before: u64,
    l: &Leader<N>,
) -> Result<Mark> {
    let p = checked(n.projection())?;
    let c = checked(n.closure())?;
    if p.head != *l.head() {
        return Err("different applied cut".into());
    }
    let (open_handles, retired, retire_ns) = n.wave_retirement();
    Ok(Mark {
        open_handles,
        retired,
        retire_ns,
        member,
        ledger_sequence: checked(n.ledger_cut())?.sequence,
        vote_bytes: checked(n.ledger_frame_bytes())?
            .checked_sub(before)
            .ok_or("ledger shrank")?,
        installed: p.durable,
        pending: p.debt,
        proof_through: c.durable.slot,
        carried: c.debt,
        folds: c.work.folds,
        seals: c.work.seals,
    })
}

pub(crate) fn totals<N: Network>(
    n: &Replica,
    member: u8,
    start: &Snapshot,
    dir: &Path,
    l: &Leader<N>,
) -> Result<Totals> {
    let s = checked(n.snapshot())?;
    let p = checked(n.projection())?;
    let c = checked(n.closure())?;
    if s.head != *l.head() || s.pending.is_some() || c.debt != 0 || p.debt != 0 || p.head != s.head
    {
        return Err("undrained cut".into());
    }
    let mut files = vec![];
    for entry in fs::read_dir(dir.join(member.to_string())).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().into_string().map_err(|_| "bad path")?;
        if name == "view" || name.starts_with("view-") {
            let meta = entry
                .path()
                .join("store.qdb")
                .symlink_metadata()
                .map_err(|e| e.to_string())?;
            if !meta.is_file() {
                return Err("invalid catalog".into());
            }
            files.push(wave::File {
                dir: name,
                bytes: meta.len(),
                blocks: meta.blocks(),
            });
        }
    }
    files.sort_by(|a, b| a.dir.cmp(&b.dir));
    let (remaining, retired, retire_ns) = n.wave_retirement();
    if remaining != 0 {
        return Err("open retired catalog".into());
    }
    Ok(Totals {
        retired,
        retire_ns,
        member,
        ledger_end: checked(n.ledger_cut())?.sequence,
        ledger_bytes: s
            .work
            .ledger_bytes
            .checked_sub(start.work.ledger_bytes)
            .ok_or("ledger reset")?,
        ledger_growth: s.ledger.checked_sub(start.ledger).ok_or("ledger shrank")?,
        projection_growth: s
            .projection
            .checked_sub(start.projection)
            .ok_or("projection shrank")?,
        catalog_commits: p.work.catalog_commits,
        owner_commits: p.work.owner_commits,
        installed: p.durable,
        proof_through: c.durable.slot,
        folds: c.work.folds,
        seals: c.work.seals,
        active_files: files,
    })
}

fn measure(root: &Path, seed: &backup::Seal, index: usize, case: Case) -> Result<Sample> {
    let dir = root.join(format!("history-{index:03}"));
    backup::restore(&root.join("seed"), seed, &dir)?;
    let link = Link::open(&dir, seed.config, true, Study::Cut)?;
    if case.batch_retirement() {
        for n in &link.nodes {
            checked(
                n.lock()
                    .map_err(|_| "voter lock")?
                    .retire_waves_on_flush(true),
            )?;
        }
    }
    let mut l = checked(Leader::elect(seed.config, 2, &link))?;
    if *l.head() != seed.head {
        return Err("different seed".into());
    }
    let mut lower = view(&l, 0, 0, None)?;
    let mut groups = vec![];
    for g in 0..if case.shape == Shape::Reply { 1 } else { 3 } {
        groups.push(group(&l, case.shape, g, false)?);
    }
    let node = |i: usize| link.nodes[i].lock().map_err(|_| "voter lock".to_owned());
    let base = [checked(node(0)?.snapshot())?, checked(node(1)?.snapshot())?];
    let mut prior = [base[0].ledger, base[1].ledger];
    link.take()?;
    let clock = link.clock;
    let start_ns = ns(clock);
    let mut steps = vec![];
    let mut train = None;
    let mut from = start_ns;
    for g in 0..case.releases() {
        let inputs_ns = if case.shape == Shape::Reply && g > 0 {
            groups.push(group(&l, case.shape, g, false)?);
            ns(clock)
        } else {
            from
        };
        let (launched_ns, release_ns, batch) = if case.path == Schedule::InlineSeal {
            let candidate = checked(l.prepare_cut(CutMode::InlineSeal, &groups[g]))?;
            let release = ns(clock);
            (release, release, checked(l.publish_cut(candidate))?)
        } else {
            let launched = if g == 0 || !case.advance() {
                let offer = if case.advance() {
                    groups.as_slice()
                } else {
                    &groups[g..g + 1]
                };
                train = Some(checked(l.stage_waves(offer))?);
                ns(clock)
            } else {
                inputs_ns
            };
            let next = train.as_mut().ok_or("missing wave")?;
            checked(l.await_wave(next))?;
            let release = ns(clock);
            (launched, release, checked(l.publish_wave(next))?)
        };
        let ack_ns = ns(clock);
        if batch.reused != [false; WIDTH] || l.head().slot != (g + 1) as u64 * WIDTH as u64 {
            return Err("unexpected retry or cut".into());
        }
        let observed = |i: usize| mark(&*node(i)?, i as u8, prior[i], &l);
        let members = [observed(0)?, observed(1)?];
        let upper = view(&l, 0, 0, None)?;
        let Answer::Feed(page) = checked(l.read(0, Read::Follow(lower, upper.clone(), WIDTH)))?
        else {
            return Err("missing follow".into());
        };
        if page.view != upper || page.next.is_some() {
            return Err("incomplete follow".into());
        }
        lower = upper;
        let read_ns = ns(clock);
        let flushed_ns = if case.path == Schedule::InlineSeal {
            link.drain()?;
            ns(clock)
        } else {
            read_ns
        };
        for (i, p) in prior.iter_mut().enumerate() {
            *p = checked(node(i)?.ledger_frame_bytes())?;
        }
        let delivered = sha(&encode(&page.items)?);
        let tip = l.head().digest.clone();
        let decisions = json!(batch.outcomes);
        let end_ns = ns(clock);
        steps.push(Step {
            inputs_ns,
            launched_ns,
            release_ns,
            ack_ns,
            read_ns,
            flushed_ns,
            end_ns,
            tip,
            decisions,
            delivered,
            members,
        });
        from = end_ns;
    }
    for i in 0..2 {
        for path in checked(node(i)?.abandon_waves())? {
            link.waves
                .lock()
                .map_err(|_| "wave records")?
                .push(observe(clock, i as u8, &path, true));
        }
    }
    let abandoned_ns = ns(clock);
    if case.path != Schedule::InlineSeal {
        link.drain()?;
    }
    let drained_ns = ns(clock);
    let total = |i: usize| totals(&*node(i)?, i as u8, &base[i], &dir, &l);
    let totals = [total(0)?, total(1)?];
    let copies = std::mem::take(&mut *link.waves.lock().map_err(|_| "wave records")?);
    let raw = encode(&link.take()?)?;
    save(&root.join(format!("wave-{index:03}.json")), &raw)?;
    let (live, views_sha256) = cuts(&l)?;
    let live_retries_sha256 = sha(&encode(&retry(&mut l, &groups, &steps)?)?);
    let head = l.head().clone();
    drop(l);
    drop(link);
    let open = Instant::now();
    let link = Link::open(&dir, seed.config, false, Study::Late)?;
    let mut again = checked(Leader::elect(seed.config, 3, &link))?;
    let reopen_ns = ns(open);
    let retries = retry(&mut again, &groups, &steps)?;
    let (recovered, reopened_views_sha256) = cuts(&again)?;
    if *again.head() != head || live != recovered || reopened_views_sha256 != views_sha256 {
        return Err("changed history".into());
    }
    Ok(Sample {
        case,
        wire_sha256: sha(&raw),
        start_ns,
        steps,
        abandoned_ns,
        drained_ns,
        reopen_ns,
        totals,
        copies,
        cuts: live,
        recovered,
        views_sha256,
        reopened_views_sha256,
        live_retries_sha256,
        retry: retries,
        reopened_head: head.digest,
    })
}

pub fn run(root: &Path) -> Result<Value> {
    mkdir(root)?;
    let genesis = root.join("genesis");
    let db = Local::create(&genesis, [10, 20, 30])?;
    let (config, head) = (db.config(), db.head().clone());
    drop(db);
    let seed = backup::capture(&genesis, config, &head, &root.join("seed"))?;
    let binary = std::env::current_exe()
        .and_then(fs::read)
        .map_err(|e| e.to_string())?;
    let samples = wave::schedule()
        .into_iter()
        .enumerate()
        .map(|(i, c)| measure(root, &seed, i, c))
        .collect::<Result<Vec<_>>>()?;
    let report = Report {
        schema: wave::SCHEMA.into(),
        profile: order::PROFILE.into(),
        qualification: "none".into(),
        binary_sha256: sha(&binary),
        genesis_sha256: seed.sha256,
        domain: config.domain.0,
        samples,
    };
    let raw = encode(&report)?;
    write(&root.join("report.json"), &report)?;
    Ok(
        json!({"schema":wave::SCHEMA,"sha256":sha(&raw),"samples":report.samples.len(),"qualification":"none"}),
    )
}
