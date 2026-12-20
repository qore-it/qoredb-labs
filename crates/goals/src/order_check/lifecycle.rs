//! Validate each observation against application, witnessed ballots and the drained stores.
use super::*;
use order::lifecycle as data;
use qoredb_goals::{canonical::digest_of, convergence::lifecycle as plan};
use serde::Serialize;

mod blocks;
mod metrics;
mod physical;
mod rank;

pub(super) const FLAGS: &[&str] = &[
    "plan", "prices", "upstream", "owner", "layout", "bin", "work", "sha256", "stores", "out",
];

const LIMIT: u64 = 120_000_000_000;

#[derive(Clone, Copy, Default, Serialize)]
struct Window {
    gap_ns: u64,
    sync_ns: u64,
    capture_ns: u64,
    verify_ns: u64,
    drain_ns: u64,
    accounting_ns: u64,
    buffer_bytes: u64,
    ledger: u64,
    projection: u64,
    block_bytes: u64,
    postings: u64,
    frame_fit: bool,
}

#[derive(Serialize)]
pub(super) struct Row {
    arm: data::Arm,
    pub(super) base: layout::Row,
    windows: [Window; 3],
    groups: [[u64; 2]; 3],
    search_ns: [[u64; 2]; 3],
}

fn check_receipt(
    s: &data::Sample,
    g: usize,
    trace: &[Exchange],
    domain: [u8; 16],
) -> Result<Window> {
    let r = &s.receipts[g];
    let step = &s.base.history.steps[g];
    let first = s
        .base
        .rounds
        .iter()
        .find(|b| b.begin >= step.ack_ns && b.end <= step.read_ns)
        .ok_or_else(|| bad("missing post-ACK broadcast"))?;
    require(
        r.audit == step.members
            && step.read_ns < r.checked_ns
            && r.checked_ns < step.flushed_ns
            && step.flushed_ns < step.end_ns
            && r.capture.is_some() == s.arm.passive
            && r.sync_end_ns.is_some() != s.arm.passive,
        "lost, changed or late lifecycle observation",
    )?;
    let buffer_bytes = serde_json::to_vec(&(r, &step.members))?.len() as u64 + s.mailbox_bytes;
    require(
        buffer_bytes <= plan::RECEIPT,
        "receipt memory exceeds reservation",
    )?;
    let mut w = Window {
        buffer_bytes,
        gap_ns: first.begin - step.ack_ns,
        verify_ns: r.checked_ns - step.read_ns,
        drain_ns: step.flushed_ns - r.checked_ns,
        accounting_ns: step.end_ns - step.flushed_ns,
        ..Window::default()
    };
    if let Some(end) = r.sync_end_ns {
        require(
            step.ack_ns < end && end <= first.begin,
            "synchronous inspection outside gap",
        )?;
        w.sync_ns = end - step.ack_ns;
    }
    let mut learned = [false; 2];
    for e in trace
        .iter()
        .filter(|e| e.start_ns >= step.release_ns && e.finish_ns <= step.ack_ns)
    {
        let p: Value = serde_json::from_str(&e.request)?;
        if p["call"].get("LearnRun").is_none() {
            continue;
        }
        let id = number(&p, "member")? as usize;
        let work = e.cut.as_ref().ok_or_else(|| bad("unwitnessed learning"))?;
        require(
            id < 2
                && !learned[id]
                && work["checked_frames"] == 1
                && work["checked_bytes"] == r.audit[id].vote_bytes,
            "missing or duplicated voter charge",
        )?;
        learned[id] = true;
        if let Some(c) = &r.capture {
            let a = &c[id];
            let [begin, end] = a.interval;
            require(
                usize::from(a.member) == id
                    && a.term == 2
                    && a.domain == domain
                    && a.generation == 1
                    && a.through == ((g + 1) * 8) as u64
                    && a.policy == 0
                    && a.digest == step.tip
                    && e.start_ns <= begin
                    && begin < end
                    && end <= e.finish_ns,
                "stale receipt or capture outside voter application",
            )?;
            w.capture_ns = w.capture_ns.max(end - begin);
        }
    }
    require(learned == [true; 2], "incomplete activation coverage")?;
    Ok(w)
}

fn storage(
    s: &data::Sample,
    windows: &mut [Window; 3],
    expected: &[blocks::Work; 3],
) -> Result<()> {
    let h = &s.base.history;
    let mut before = [data::Reading::default(); 2];
    for (g, w) in windows.iter_mut().enumerate() {
        let work = expected[g];
        let slot = (g + 1) as u64 * 8;
        for (id, prior) in before.iter_mut().enumerate() {
            let p = s.drained[g][id];
            let t = &h.totals[id];
            let m = &h.steps[g].members[id];
            require(
                p.installed == slot
                    && p.proof_through == slot
                    && p.catalog_commits == slot / 8
                    && p.owner_commits == slot / 4
                    && m.installed == prior.installed
                    && m.proof_through == prior.proof_through
                    && p.ledger <= t.ledger_growth
                    && p.projection <= t.projection_growth
                    && p.ledger > prior.ledger + m.vote_bytes
                    && p.projection > prior.projection
                    && (p.blocks, p.block_bytes, p.postings)
                        == (work.blocks, work.bytes, work.postings),
                "unpaid proof, installation, block or posting work",
            )?;
            w.ledger += p.ledger - prior.ledger;
            w.projection += p.projection - prior.projection;
            w.block_bytes += p.block_bytes - prior.block_bytes;
            w.postings += p.postings - prior.postings;
            *prior = p;
        }
        let limit = plan::PROJECTIONS[usize::from(s.arm.frontier)];
        w.frame_fit = w.ledger <= plan::LEDGER && w.projection <= limit;
        let expected_groups = if s.arm.frontier {
            [work.groups; 2]
        } else {
            let hit = if s.base.case.shape == order::wave::Shape::Reply {
                g as u64 + 1
            } else {
                1
            };
            [hit, 0]
        };
        require(
            s.groups[g] == expected_groups
                && s.search_ns[g].iter().all(|v| (1..=LIMIT).contains(v)),
            "ranked retrieval work changed",
        )?;
    }
    require(
        before
            .iter()
            .zip(&h.totals)
            .all(|(p, t)| p.ledger == t.ledger_growth && p.projection == t.projection_growth),
        "drain totals disagree",
    )?;
    Ok(())
}

pub(super) fn replay(
    root: &Path,
    stores: &Path,
    r: &data::Report,
    schedule: &[(data::Arm, order::layout::Case)],
    mut review: impl FnMut(usize, &[Option<Value>; 2], &[Exchange]) -> Result<()>,
) -> Result<(Vec<Row>, Value)> {
    require(
        !schedule.is_empty() && r.samples.len() == schedule.len(),
        "incomplete lifecycle schedule",
    )?;
    let seed = physical::Seed::open(stores, r)?;
    let mut prices = vec![];
    for shape in [order::wave::Shape::Guarded, order::wave::Shape::Reply] {
        let ranking = rank::expected(shape)?;
        for frontier in [false, true] {
            prices.push((
                shape,
                frontier,
                ranking.clone(),
                blocks::prices(r.domain, shape, frontier)?,
            ));
        }
    }
    let mut checked = vec![];
    let cases = schedule
        .iter()
        .zip(&r.samples)
        .map(|((_, case), s)| (*case, &s.base));
    let addressed = r.schema == order::address::SCHEMA;
    let rows = layout::replay(root, r.domain, addressed, cases, |i, trace, volumes| {
        seed.check_volumes(volumes)?;
        let s = &r.samples[i];
        let arm = schedule[i].0;
        let (_, _, ranking, work) = prices
            .iter()
            .find(|(shape, f, _, _)| (*shape, *f) == (s.base.case.shape, arm.frontier))
            .ok_or_else(|| bad("missing lifecycle oracle"))?;
        require(
            s.arm == arm
                && &s.ranking == ranking
                && s.mailbox_bytes <= plan::RECEIPT
                && (s.mailbox_bytes > 0) == arm.passive,
            "wrong treatment, ranked answers or evidence buffers",
        )?;
        let mut windows = [Window::default(); 3];
        for (g, w) in windows.iter_mut().enumerate() {
            *w = check_receipt(s, g, trace, r.domain)?;
        }
        storage(s, &mut windows, work)?;
        review(i, volumes, trace)?;
        checked.push(windows);
        Ok(())
    })?;
    for s in &r.samples {
        let same = r
            .samples
            .iter()
            .filter(|t| t.base.case.shape == s.base.case.shape);
        require(
            same.into_iter().all(|t| {
                let changed = addressed && t.base.case.arm.slices() != s.base.case.arm.slices();
                t.base.records == s.base.records
                    && t.base.history.reopened_head == s.base.history.reopened_head
                    && (changed
                        || t.base
                            .history
                            .steps
                            .iter()
                            .zip(&s.base.history.steps)
                            .all(|(x, y)| x.members == y.members))
                    && (s.arm.frontier != t.arm.frontier
                        || t.drained == s.drained
                        || (changed
                            && t.drained
                                .iter()
                                .flatten()
                                .zip(s.drained.iter().flatten())
                                .all(|(x, y)| {
                                    *x == data::Reading {
                                        ledger: x.ledger,
                                        ..*y
                                    }
                                })))
                    && (s.arm.passive != t.arm.passive || t.mailbox_bytes == s.mailbox_bytes)
            }),
            "matched histories disagree on frontiers or charges",
        )?;
    }
    let checked_rows = rows
        .into_iter()
        .zip(checked)
        .zip(&r.samples)
        .map(|((base, windows), s)| Row {
            arm: s.arm,
            base,
            windows,
            groups: s.groups,
            search_ns: s.search_ns,
        })
        .collect();
    Ok((checked_rows, seed.audit(r)?))
}

pub(super) fn run(cli: &Cli, root: &Path, raw: &[u8], pin: &str) -> Result<ExitCode> {
    let r: data::Report = serde_json::from_slice(raw)?;
    require(
        r.schema == data::SCHEMA
            && r.plan_sha256 == sha256_hex(plan::PLAN)
            && r.qualification == "none"
            && is_sha256(&r.genesis_sha256)
            && serde_json::to_vec(&r)? == raw,
        "invalid lifecycle report",
    )?;
    pinned(
        Path::new(required(cli, "bin")?),
        &r.binary_sha256,
        256 << 20,
    )?;
    let stores = cli.flags.get("stores").map_or(root, Path::new);
    let (samples, physical) = replay(root, stores, &r, &data::schedule(), |_, _, _| Ok(()))?;
    let space = progress::lifecycle_space(cli)?;
    require(
        space["summary"]["scalar_admitted"] == true,
        "unfunded lifecycle challenge",
    )?;
    let summary = metrics::summarize(&samples)?;
    progress::emit(
        cli,
        &json!({"schema":"qoredb-goals/verify-lifecycle/v2","verified":true,"physical":physical,
        "report_sha256":pin,"plan_sha256":r.plan_sha256,"binary_sha256":r.binary_sha256,
        "space_sha256":digest_of(&space)?,"layout_receipt_sha256":space["layout_receipt_sha256"],
        "domain":r.domain,"genesis_sha256":r.genesis_sha256,"summary":summary,"model":space["summary"],"samples":samples,
        "hardware_verified":false,"deployment_authorized":false,"qualification_evidence":false,"representative":false,
        "limits":["Trusted local measurements, not authenticated transport, independent storage or attested clocks.",
            "Growth counts stored frames, not physical traffic. No hot prefix was retired.",
            "Both treatments include the full post-read audit. Reopen and historical search are separate probes."]}),
    )
}
