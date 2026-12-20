use super::*;
use crate::order_check::ledger::{ballots, charge, put};

mod layout;
pub(in crate::order_check) use layout::{layout_ledger, q69_rows};

fn interval([start, end]: [u64; 2]) -> bool {
    start < end && end <= LIMIT
}
fn size([start, end]: [u64; 2]) -> u64 {
    end - start
}

fn copies(s: &Sample, h: &Expected, id: usize, b: &mut Bill) -> Result<()> {
    let mut seen = BTreeSet::new();
    let mut images: Vec<_> = s
        .copies
        .iter()
        .filter(|p| usize::from(p.member) == id)
        .collect();
    images.sort_by_key(|p| p.fork[0]);
    require(
        images.len() == s.case.builds(),
        "wrong private preparation count",
    )?;
    let mut busy = 0;
    let mut installs = 0;
    let mut construction = 0;
    let mut forks = 0;
    let mut verification = 0;
    let mut unused = 0;
    let mut overlap = 0;
    for (g, &p) in images.iter().enumerate() {
        require(
            p.catalog.len() == 32
                && p.catalog
                    .bytes()
                    .all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase())
                && seen.insert(format!("view-{}", p.catalog))
                && p.pin == h.pins[WIDTH * (g + 1)]
                && p.validated == WIDTH as u64
                && p.staged_positions == WIDTH as u64
                && p.catalog_commits == 1
                && p.owner_commits == 2
                && p.abandoned == (g >= s.steps.len())
                && (1..=1 << 32).contains(&p.file_bytes)
                && (1..=1 << 32).contains(&p.installed_file_bytes)
                && (g == 0 || images[g - 1].installed_file_bytes == p.file_bytes)
                && (1..=1 << 30).contains(&p.peak_bytes),
            "wrong private root, coverage, storage or abandoned work",
        )?;
        require(
            [p.fork, p.build, p.install, p.verify]
                .into_iter()
                .all(interval)
                && p.fork[1] <= p.build[0]
                && p.build[1] == p.install[0]
                && p.install[1] == p.verify[0]
                && p.verify[1] <= p.ready
                && p.ready <= s.abandoned_ns,
            "bad private worker clock",
        )?;
        if g == 0 || !s.case.advance() {
            let step = &s.steps[g];
            require(
                step.inputs_ns <= p.fork[0] && p.fork[1] <= step.launched_ns,
                "fork preceded actual caller inputs",
            )?;
        } else {
            let prev = images[g - 1];
            require(
                prev.verify[1] <= p.fork[0] && p.fork[1] <= prev.ready && prev.ready <= p.build[0],
                "successor did not copy the verified predecessor before handoff",
            )?;
            if !p.abandoned {
                let prior = &s.steps[g - 1];
                let shared = p.verify[1]
                    .min(prior.ack_ns)
                    .saturating_sub(p.build[0].max(prior.release_ns));
                overlap += shared;
                b.concurrent += u64::from(shared != 0);
            }
        }
        if let Some(step) = s.steps.get(g) {
            require(p.ready <= step.release_ns, "release before installed cut")?;
        }
        let duration = size(p.fork) + p.verify[1] - p.build[0];
        busy += duration;
        forks += size(p.fork);
        verification += size(p.verify);
        if p.abandoned {
            unused += duration;
        }
        construction += size(p.build);
        installs += size(p.install);
        b.copied += p.file_bytes;
        b.clones += u64::from(p.reflink);
        b.abandoned += u64::from(p.abandoned);
    }
    b.install = b.install.max(installs);
    b.fork = b.fork.max(forks);
    b.verify = b.verify.max(verification);
    b.unused_ns = b.unused_ns.max(unused);
    b.preparing = b.preparing.max(busy);
    b.build = b.build.max(construction);
    b.overlap = b.overlap.max(overlap);
    let files = &s.totals[id].active_files;
    if !images.is_empty() {
        let active = images[s.case.releases() - 1];
        let name = format!("view-{}", active.catalog);
        require(
            files
                .iter()
                .any(|f| f.dir == name && f.bytes == active.installed_file_bytes),
            "selected file differs from private installation",
        )?;
    }
    seen.insert("view".into());
    for f in files {
        require(
            seen.remove(&f.dir)
                && (1..=1 << 32).contains(&f.bytes)
                && (1..=1 << 28).contains(&f.blocks),
            "changed catalog inventory",
        )?;
        b.catalog_bytes += f.bytes;
        b.allocated += 512 * f.blocks;
    }
    require(
        seen.is_empty(),
        "missing private or previously active catalog",
    )
}

pub(super) fn check(s: &Sample, h: &Expected, b: &mut Bill) -> Result<()> {
    let inline = s.case.path == Schedule::InlineSeal;
    let count = s.case.releases() as u64;
    let selected = if inline { 0 } else { count };
    let seals = if inline { count } else { 1 };
    let folds = count - seals;
    require(
        s.copies.len() == 2 * s.case.builds(),
        "missing worker or extra speculative work",
    )?;
    for (id, t) in s.totals.iter().enumerate() {
        copies(s, h, id, b)?;
        let mut vote_bytes = 0;
        let mut closed = 0;
        for (g, step) in s.steps.iter().enumerate() {
            let m = &step.members[id];
            let base = g as u64 * WIDTH as u64;
            let end = base + WIDTH as u64;
            let held = if s.case.batch_retirement() { g + 1 } else { 0 };
            let retired = if inline || held > 0 { 0 } else { g as u64 + 1 };
            let sealed = if inline { g as u64 } else { 0 };
            require(
                usize::from(m.member) == id
                    && m.ledger_sequence == 4 + g as u64 + sealed
                    && m.installed == if inline { base } else { end }
                    && m.pending == end - m.installed
                    && m.proof_through == base
                    && m.carried == WIDTH as u64
                    && m.folds == g as u64 - sealed
                    && m.seals == sealed
                    && (1..=1 << 24).contains(&m.vote_bytes),
                "unresolved, installed or proof frontier changed",
            )?;
            require(
                m.open_handles == held
                    && m.retired == retired
                    && m.retire_ns >= closed
                    && m.retire_ns - closed <= step.ack_ns - step.release_ns
                    && (m.retire_ns > 0) == (retired > 0),
                "unpaid retirement at acknowledgement",
            )?;
            closed = m.retire_ns;
            vote_bytes += m.vote_bytes;
        }
        require(
            usize::from(t.member) == id
                && t.installed == count * WIDTH as u64
                && t.proof_through == t.installed
                && t.catalog_commits == count
                && t.owner_commits == 2 * count
                && t.folds == folds
                && t.seals == seals
                && t.ledger_end == 3 + count + seals
                && t.ledger_growth > vote_bytes
                && [t.ledger_bytes, t.ledger_growth, t.projection_growth]
                    .iter()
                    .all(|v| (1..=1 << 30).contains(v)),
            "unfinished installation, proof or storage charge",
        )?;
        require(
            t.retired == selected
                && t.retire_ns >= closed
                && t.retire_ns - closed <= s.drained_ns - s.abandoned_ns
                && (t.retire_ns != closed) == s.case.batch_retirement(),
            "retired handles missing from drain",
        )?;
        b.projection_growth += t.projection_growth;
        b.witness_bytes += vote_bytes;
        b.ledger_growth += t.ledger_growth;
        b.retires += t.retired;
        b.retire_ns = b.retire_ns.max(t.retire_ns);
    }
    for g in 0..s.case.builds() {
        let [left, right] = [image(s, 0, g)?, image(s, 1, g)?];
        require(
            left.peak_bytes == right.peak_bytes && left.catalog != right.catalog,
            "voters disagree on staged size or reuse a private identity",
        )?;
    }
    if inline {
        b.install = s.steps.iter().map(|p| p.flushed_ns - p.read_ns).sum();
        b.preparing = b.install;
    }
    Ok(())
}

pub(in crate::order_check) fn image(s: &Sample, id: usize, group: usize) -> Result<&Image> {
    s.copies
        .iter()
        .find(|c| usize::from(c.member) == id && c.pin["through"] == ((group + 1) * WIDTH))
        .ok_or_else(|| bad("missing prepared image"))
}

pub(in crate::order_check) fn state(
    s: &Sample,
    h: &Expected,
    cfg: &Value,
    id: usize,
    owners: &Value,
    g: usize,
) -> Result<Value> {
    let head = if g == 0 {
        &h.runs[0].parent
    } else {
        &h.runs[g - 1].tip
    };
    let mut status =
        json!({"config":cfg,"member":id,"term":2,"head":head,"accepted":null,"volumes":owners});
    if s.case.path != Schedule::InlineSeal && g != 0 {
        let data = image(s, id, g - 1)?;
        status["catalog"] = json!({"id":data.catalog,"tip":head,"pin":h.pins[g*WIDTH]});
    }
    Ok(status)
}

pub(in crate::order_check) fn certificates(run: &history::Run) -> Result<Vec<Value>> {
    run.heads
        .iter()
        .map(|h| {
            put(
                &format!("slot/{}", h["slot"]),
                &json!({"next":h,"votes":[0,1]}),
            )
        })
        .collect()
}

fn charges<F>(
    s: &Sample,
    h: &Expected,
    cfg: &Value,
    id: usize,
    owners: &Value,
    mut votes: F,
) -> Result<(u64, u64)>
where
    F: FnMut(&history::Run) -> Result<Vec<Value>>,
{
    let inline = s.case.path == Schedule::InlineSeal;
    let mut seq = 3;
    let mut bytes = 0;
    for g in 0..s.steps.len() {
        let run = &h.runs[g];
        let mut row = state(s, h, cfg, id, owners, g)?;
        row["accepted"] = json!({"term":2,"next":run.tip,"prefix":&run.heads[..WIDTH-1]});
        let mut entries = votes(run)?;
        if !inline && g > 0 {
            entries.extend(certificates(&h.runs[g - 1])?);
        }
        entries.push(put("quorum/v1", &row)?);
        seq += 1;
        bytes += charge(&format!("write/{seq}"), &entries)?;
        if inline || g + 1 == s.steps.len() {
            let mut proof = certificates(run)?;
            proof.push(put("quorum/v1", &state(s, h, cfg, id, owners, g + 1)?)?);
            seq += 1;
            bytes += charge(&format!("write/{seq}"), &proof)?;
        }
    }
    Ok((seq, bytes))
}

pub(super) fn ledger(
    s: &Sample,
    h: &Expected,
    cfg: &Value,
    volumes: &[Option<Value>; 2],
) -> Result<()> {
    for (id, owners) in volumes.iter().enumerate() {
        let owners = owners
            .as_ref()
            .ok_or_else(|| bad("unidentified storage owner"))?;
        let (seq, bytes) = charges(s, h, cfg, id, owners, |run| ballots(run, Arm::InlineSeal))?;
        require(
            seq == s.totals[id].ledger_end && bytes == s.totals[id].ledger_bytes,
            "serialized approval or proof charges disagree",
        )?;
    }
    Ok(())
}
