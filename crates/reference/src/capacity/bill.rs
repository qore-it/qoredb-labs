use super::{
    Arm,
    meter::{Flush, Offer, Run},
};
use crate::{Result, mixed::DEADLINE};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Bill {
    pub payload: u64,
    pub offered_bps: u64,
    pub ack_bps: u64,
    pub served_bps: u64,
    pub ack_ns: [u64; 3],
    pub service_ns: [u64; 3],
    pub checked_ns: [u64; 3],
    pub first_wait_ns: u64,
    pub last_wait_ns: u64,
    pub max_wait_ns: u64,
    pub peak_waiting: u64,
    pub timely: u64,
    pub foreground: u64,
    pub writer: u64,
    pub decision: u64,
    pub read: u64,
    pub history: u64,
    pub stream: u64,
    pub oracle: u64,
    pub voter: [u64; 3],
    pub accept: [u64; 3],
    pub learn: [u64; 3],
    pub contention: [u64; 3],
    pub rpc_bytes: u64,
    pub read_calls: u64,
    pub ack_calls: u64,
    pub copy: u64,
    pub install: u64,
    pub donor: u64,
    pub copied_bytes: u64,
    pub peak_debt: u64,
    pub end_debt: u64,
    pub overlapped: u64,
    pub audit: u64,
    pub audit_peak: u64,
    pub horizon: u64,
    pub drain: u64,
    pub deadline_fit: bool,
    pub reserved: bool,
    pub busy_fit: bool,
    pub free_writer: bool,
    pub free_reads: bool,
    pub free_copy: bool,
}

fn pct(mut v: Vec<u64>) -> [u64; 3] {
    v.sort_unstable();
    [50, 95, 99].map(|p| v[(p * v.len()).div_ceil(100) - 1])
}

fn audit(run: &Run) -> Result<(u64, u64)> {
    if run.audits.len() != 2 * (run.offers.len() + 3) {
        return Err("wrong audit count".into());
    }
    let mut peak = 0;
    let mut busiest = 0;
    for member in 1..=2 {
        let rows: Vec<_> = run
            .audits
            .iter()
            .filter(|x| x["member"] == member)
            .collect();
        if rows.len() != run.offers.len() + 3 {
            return Err("missing audit sample".into());
        }
        let mut position = 0;
        for (i, sample) in rows.iter().enumerate() {
            let p = &sample["progress"];
            let at = p["audited_through"].as_u64().ok_or("no audit progress")?;
            let tip = p["target"]["sequence"].as_u64().ok_or("no ledger target")?;
            let expected = run.base + run.case.width() * i.min(run.offers.len()) as u64;
            if at < position
                || at > tip
                || sample["domain_slot"] != expected
                || !p["failure"].is_null()
                || i + 1 == rows.len() && tip != at
            {
                return Err("ledger audit gap".into());
            }
            position = at;
            peak = peak.max(p["peak_lag"].as_u64().ok_or("no lag")?);
            busiest = busiest.max(p["service_ns"].as_u64().ok_or("no audit work")?);
        }
    }
    if busiest > 86_400_000_000_000 {
        return Err("audit outside supported interval".into());
    }
    Ok((busiest, peak))
}

fn virtual_fit(
    run: &Run,
    free_writer: bool,
    free_reads: bool,
    free_copy: bool,
    audit: u64,
) -> bool {
    let horizon = run.case.period() * run.case.groups;
    let mut fg = 0;
    let mut finish = 0;
    let mut copy_finish = 0;
    let mut times = vec![];
    for r in &run.offers {
        let write = if free_writer { 0 } else { r.ack - r.start };
        let after = r.complete - r.ack - if free_reads { r.work.total_ns } else { 0 };
        let ack = finish.max(r.due) + write;
        if ack - r.due > DEADLINE {
            return false;
        }
        times.push(ack);
        finish = ack + after;
        fg += write + after;
    }
    let mut copy = 0;
    if !free_copy {
        for row in &run.transfers {
            let at = if row.target == run.base {
                0
            } else {
                times[((row.target - run.base) / run.case.width() - 1) as usize]
            };
            let amount = row.end_ns - row.start_ns;
            copy += amount;
            copy_finish = copy_finish.max(at) + amount;
        }
    }
    finish.max(copy_finish) <= horizon && fg.max(copy).max(audit) * 5 <= 4 * horizon
}

fn charge(
    flush: &Flush,
    cut: u64,
    width: u64,
    voter: &mut [u64; 3],
    contention: &mut [u64; 3],
) -> Result<()> {
    for (v, work) in flush.voters.iter().enumerate() {
        if work.member != v + 1
            || work.through != cut
            || work.debt != width
            || work.commits != 1
            || work.service_ns == 0
            || work.wait_ns.saturating_add(work.service_ns) > flush.end - flush.start
        {
            return Err("wrong serving frontier".into());
        }
        voter[v + 1] += work.service_ns;
        contention[v + 1] += work.wait_ns;
    }
    Ok(())
}

fn pair(
    r: &Offer,
    arm: Arm,
    cut: u64,
    voter: &mut [u64; 3],
    contention: &mut [u64; 3],
) -> Result<()> {
    let Some(p) = &r.pair else {
        return Err("missing pair".into());
    };
    let prepared = matches!(arm, Arm::Span | Arm::Log);
    if ![r.start, p.build, r.proposal, p.first_ack, r.ack].is_sorted()
        || p.early_flush.is_some() != (arm == Arm::Four)
        || p.intermediate.through != cut - 4
        || p.intermediate.positions != [cut - 7, cut - 6, cut - 5]
        || p.intermediate.subscriber_pages != 2
        || p.decision.calls == 0
        || p.decision.calls > r.foreground.calls
        || p.decision.bytes == 0
        || p.decision.bytes > r.foreground.bytes
        || p.decision.learn != r.foreground.learn
        || p.decision.accept != r.foreground.accept
        || p.identity.is_some() != prepared
        || p.deposits.len() != if prepared { 2 } else { 0 }
    {
        return Err("invalid pair accounting".into());
    }
    if let Some(flush) = &p.early_flush {
        if ![p.first_ack, flush.start, flush.end, r.ack].is_sorted() {
            return Err("unpaid first install".into());
        }
        charge(flush, cut - 4, 4, voter, contention)?;
    } else if p.first_ack != r.ack {
        return Err("early shared ACK".into());
    }
    if let Some(id) = &p.identity {
        if id.len() != 64 || !id.bytes().all(|v| v.is_ascii_hexdigit()) {
            return Err("invalid preparation identity".into());
        }
        for (i, d) in p.deposits.iter().enumerate() {
            if d.member as usize != i + 1
                || d.verified != 8
                || d.commands == 0
                || d.owners.contains(&0)
                || d.image > d.owners[1]
                || (d.image > 0) != (arm == Arm::Span)
                || d.build_us.saturating_add(d.stage_us) > (r.proposal - p.build) / 1000
            {
                return Err("incomplete protected span".into());
            }
        }
    }
    Ok(())
}

pub(super) fn bill(run: &Run) -> Result<Bill> {
    run.case.validate()?;
    let n = run.case.groups;
    let width = run.case.width();
    let rows = &run.offers;
    if rows.len() as u64 != n
        || !run.isolated_refused
        || run.base != run.case.start()
        || run.through != run.case.end()
        || run.drain > 86_400_000_000_000
        || run.promote_ns == 0
    {
        return Err("incomplete timed window".into());
    }
    let (audit, audit_peak) = audit(run)?;
    let horizon = run.case.period() * n;
    let (mut voter, mut accept, mut learn, mut contention) = ([0; 3], [0; 3], [0; 3], [0; 3]);
    let mut peak_debt = 24;
    let mut waiting = 0;
    let mut last = 0;
    let mut follower = run.base - 24;
    for (i, r) in rows.iter().enumerate() {
        let i = i as u64;
        let cut = run.base + width * (i + 1);
        let w = &r.work;
        if r.id != i
            || r.due != i * run.case.period()
            || r.bytes != 1888 * width
            || r.pair.is_some() != run.case.arm.pair()
            || r.trace.through != cut
            || r.trace.positions != [cut - 3, cut - 2, cut - 1]
            || r.trace.subscriber_pages != 2
            || ![r.due, r.sent, r.start, r.proposal, r.ack, r.complete].is_sorted()
            || r.start < last
            || r.complete > run.drain
            || r.learner < follower
            || !(r.learner - follower).is_multiple_of(4)
            || r.learner > cut - width
            || w.total_ns > r.complete - r.ack
            || [
                w.point_ns,
                w.effective_ns,
                w.history_ns,
                w.ranked_ns,
                w.stream_ns,
                w.oracle_ns,
            ]
            .into_iter()
            .map(u128::from)
            .sum::<u128>()
                > u128::from(w.total_ns)
            || r.flush.is_some() != run.case.arm.tail()
        {
            return Err(format!("invalid timing, order or subscriber at offer {i}"));
        }
        if run.case.arm.pair() {
            pair(r, run.case.arm, cut, &mut voter, &mut contention)?;
        }
        if let Some(flush) = &r.flush {
            if ![r.ack + w.total_ns, flush.start, flush.end, r.complete].is_sorted() {
                return Err("unpaid installation".into());
            }
            let debt = if run.case.arm == Arm::Four { 4 } else { width };
            charge(flush, cut, debt, &mut voter, &mut contention)?;
        }
        for rpc in [&r.foreground, &r.client] {
            if rpc.calls == 0
                || rpc.calls > 1000000
                || rpc.bytes == 0
                || rpc.bytes > 1 << 40
                || (0..3).any(|j| {
                    rpc.accept[j].saturating_add(rpc.learn[j]) > rpc.service[j]
                        || rpc.wait[j].saturating_add(rpc.service[j]) > r.complete - r.start
                })
            {
                return Err("invalid voter service".into());
            }
        }
        for j in 0..3 {
            voter[j] += r.foreground.service[j] + r.client.service[j];
            accept[j] += r.foreground.accept[j];
            learn[j] += r.foreground.learn[j];
            contention[j] += r.foreground.wait[j] + r.client.wait[j];
        }
        follower = r.learner;
        peak_debt = peak_debt.max(cut - follower);
        waiting = waiting.max((r.start / run.case.period() + 1).min(n) - 1 - i);
        last = r.complete;
    }
    let mut copied = run.base - 24;
    let mut end_debt = run.through - copied;
    let mut end = 0;
    for t in &run.transfers {
        let w = &t.window;
        if w.before != copied
            || w.through.slot != copied + 4
            || t.target < run.base
            || t.target > run.through
            || t.target < w.through.slot
            || !(t.target - run.base).is_multiple_of(width)
            || ![end, t.start_ns, t.end_ns, run.drain].is_sorted()
            || t.end_ns - t.start_ns < w.elapsed_ns
            || w.elapsed_ns < w.install_ns.saturating_add(w.donor_ns)
            || w.publication.is_some() != run.case.arm.pack()
            || w.publication.is_some_and(|p| {
                p.runs != 1 || p.positions != 4 || p.catalog_commits != 1 || p.peak != 4
            })
            || w.bytes > 5 * 1048576
            || t.target
                != run.base + w.through.slot.saturating_sub(run.base).div_ceil(width) * width
            || w.bytes == 0
        {
            return Err("invalid replica transfer".into());
        }
        let posted = (t.target - run.base) / width;
        if posted > 0 && t.start_ns < rows[posted as usize - 1].ack {
            return Err("repair preceded release".into());
        }
        copied = w.through.slot;
        if t.end_ns <= horizon {
            end_debt = run.through - copied;
        }
        end = t.end_ns;
    }
    if copied != run.through
        || last > run.drain
        || voter[0] != 0
        || accept[1..].contains(&0)
        || learn[1..].contains(&0)
    {
        return Err("unreconciled service".into());
    }
    let payload = 1888 * width * n;
    let rate = |ns: u64| payload * 1_000_000_000 / ns.max(horizon);
    let sum = |f: fn(&Offer) -> u64| rows.iter().map(f).sum::<u64>();
    let latency = |f: fn(&Offer) -> u64| pct(rows.iter().map(f).collect());
    let queue: Vec<_> = rows.iter().map(|r| r.start - r.due).collect();
    let quarter = (n / 4) as usize;
    let mean = |v: &[u64]| v.iter().sum::<u64>() / quarter as u64;
    let foreground = sum(|r| r.complete - r.start);
    let copy = run
        .transfers
        .iter()
        .map(|t| t.end_ns - t.start_ns)
        .sum::<u64>();
    let timely = rows.iter().filter(|r| r.ack - r.due <= DEADLINE).count() as u64;
    let deadline_fit = timely == n && run.drain <= horizon;
    let busy_fit = foreground.max(copy).max(audit) * 5 <= 4 * horizon;
    Ok(Bill {
        payload,
        offered_bps: rate(horizon),
        ack_bps: rate(rows.last().unwrap().ack),
        served_bps: rate(run.drain),
        ack_ns: latency(|r| r.ack - r.due),
        service_ns: latency(|r| r.ack - r.start),
        checked_ns: latency(|r| r.complete - r.due),
        first_wait_ns: mean(&queue[..quarter]),
        last_wait_ns: mean(&queue[queue.len() - quarter..]),
        max_wait_ns: *queue.iter().max().unwrap(),
        peak_waiting: waiting,
        timely,
        foreground,
        writer: sum(|r| r.ack - r.start),
        decision: sum(|r| r.ack - r.proposal),
        read: sum(|r| r.work.total_ns),
        history: sum(|r| r.work.history_ns),
        stream: sum(|r| r.work.stream_ns),
        oracle: sum(|r| r.work.oracle_ns),
        voter,
        accept,
        learn,
        contention,
        rpc_bytes: sum(|r| r.client.bytes + r.foreground.bytes),
        read_calls: sum(|r| r.client.calls),
        ack_calls: sum(|r| r.foreground.calls),
        copy,
        install: run.transfers.iter().map(|t| t.window.install_ns).sum(),
        donor: run.transfers.iter().map(|t| t.window.donor_ns).sum(),
        copied_bytes: run.transfers.iter().map(|t| t.window.bytes).sum(),
        peak_debt,
        end_debt,
        overlapped: rows
            .iter()
            .filter(|r| {
                run.transfers
                    .iter()
                    .any(|t| t.start_ns < r.ack && t.end_ns > r.start)
            })
            .count() as u64,
        audit,
        audit_peak,
        horizon,
        drain: run.drain,
        deadline_fit,
        reserved: deadline_fit && busy_fit,
        busy_fit,
        free_writer: virtual_fit(run, true, false, false, audit),
        free_reads: virtual_fit(run, false, true, false, audit),
        free_copy: virtual_fit(run, false, false, true, audit),
    })
}
