use super::*;
use order::wave::Path::{Ahead, AheadDrain, InlineSeal, Single, SingleDrain};

type Row<'a> = (&'a Sample, Bill);
fn elapsed(s: &Sample) -> u64 {
    s.drained_ns - s.start_ns
}
fn ack(s: &Sample) -> u64 {
    s.steps.last().expect("checked releases").ack_ns - s.start_ns
}

fn offer_floor(s: &Sample, b: &Bill) -> u64 {
    if s.case.advance() || s.case.path == InlineSeal {
        return b.install + b.caller;
    }
    let mut workers = [vec![], vec![]];
    for image in &s.copies {
        workers[usize::from(image.member)].push(image);
    }
    for worker in &mut workers {
        worker.sort_by_key(|p| p.ready);
    }
    let span = |p: &Image| p.install[1] - p.install[0];
    b.caller
        + workers[0]
            .iter()
            .zip(&workers[1])
            .map(|(a, b)| span(a).max(span(b)))
            .sum::<u64>()
}

fn flush(s: &Sample) -> u64 {
    if s.case.path == InlineSeal {
        s.steps.iter().map(|p| p.flushed_ns - p.read_ns).sum()
    } else {
        s.drained_ns - s.abandoned_ns
    }
}

fn metrics(case: Case, rows: &[&Row<'_>]) -> Result<Value> {
    let n = rows.len();
    require(
        n == usize::from(wave::REPETITIONS),
        "missing schedule observations",
    )?;
    let med = |f: fn(&Sample, &Bill) -> u64| {
        median(&mut rows.iter().map(|(s, b)| f(s, b)).collect::<Vec<_>>())
    };
    let low = |f: fn(&Bill) -> u64| rows.iter().map(|(_, b)| f(b)).min().expect("complete rows");
    let sum = |f: fn(&Sample, &Bill) -> u64| rows.iter().map(|(s, b)| f(s, b)).sum::<u64>();
    let useful = rows[0].1.useful;
    let budget = useful * 8;
    let fits =
        |f: fn(&Sample, &Bill) -> u64| rows.iter().filter(|(s, b)| f(s, b) <= budget).count();
    let clocks = json!({
        "first_ack":med(|s,_|s.steps[0].ack_ns-s.start_ns),
        "last_ack":med(|s,_|ack(s)),
        "drain":med(|s,_|elapsed(s)),
        "after_ack":med(|s,_|s.drained_ns-s.steps.last().unwrap().ack_ns),
        "reopen":med(|s,_|s.reopen_ns),
        "caller":med(|_,b|b.caller),
        "dispatch":med(|s,_|s.steps.iter().map(|p|p.launched_ns-p.inputs_ns).sum()),
        "await_ready":med(|_,b|b.waiting),
        "release":med(|_,b|b.release),
        "vote":med(|_,b|b.voting),
        "ledger":med(|_,b|b.ledger),
        "application":med(|_,b|b.application),
        "through_feed":med(|s,_|s.steps.iter().map(|p|p.read_ns-p.ack_ns).sum()),
        "flush":med(|s,_|flush(s)),
        "finish_unused":med(|s,_|s.abandoned_ns-s.steps.last().unwrap().end_ns),
        "retirement":med(|_,b|b.retire_ns),
        "worker":med(|_,b|b.preparing),
        "fork":med(|_,b|b.fork),
        "build":med(|_,b|b.build),
        "install":med(|_,b|b.install),
        "verify":med(|_,b|b.verify),
        "unused_worker":med(|_,b|b.unused_ns),
        "overlap":med(|_,b|b.overlap),
        "free_ledger":med(|_,b|b.no_commit),
        "offer_floor":med(offer_floor)
    });
    Ok(json!({
        "shape":case.shape,"path":case.path,"histories":n,"released_windows":case.releases()*n,
        "useful_bytes":useful,"serial_budget_ns":budget,
        "through_drain_bps":useful*(n as u64)*1_000_000_000/sum(|s,_|elapsed(s)),
        "private_catalogs":sum(|s,_|s.copies.len() as u64),
        "reflinks":sum(|_,b|b.clones),"abandoned_catalogs":sum(|_,b|b.abandoned),
        "overlapping_successors":sum(|_,b|b.concurrent),
        "fits":{"drained":fits(|s,_|elapsed(s)),"release":fits(|_,b|b.release),
            "free_ledger":fits(|_,b|b.no_commit),"free_decisions":fits(|_,b|b.preparing),
            "ledger_only":fits(|_,b|b.ledger),"install_only":fits(|_,b|b.install),"offer_floor":fits(offer_floor)},
        "min_ns":{"release":low(|b|b.release),"free_ledger":low(|b|b.no_commit),
            "ledger_only":low(|b|b.ledger),"worker":low(|b|b.preparing),"install":low(|b|b.install),
            "offer_floor":rows.iter().map(|(s,b)|offer_floor(s,b)).min()},
        "median_ns":clocks,
        "median_bytes":{"peer":med(|_,b|b.wire),"ledger_growth":med(|_,b|b.ledger_growth),
            "ledger_request":med(|s,_|s.totals.iter().map(|p|p.ledger_bytes).sum()),
            "witness":med(|_,b|b.witness_bytes),"seal_growth":med(|_,b|b.ledger_growth-b.witness_bytes),
            "projection_growth":med(|_,b|b.projection_growth),"catalog_files":med(|_,b|b.catalog_bytes),
            "catalog_block_charge":med(|_,b|b.allocated),
            "fork_sources":med(|_,b|b.copied),"abandoned_staged":med(|s,_|s.copies.iter().filter(|p|p.abandoned).map(|p|p.peak_bytes).sum())},
        "retired":sum(|_,b|b.retires)
    }))
}

fn equivalent_storage(a: &Sample, b: &Sample) -> Result<bool> {
    for g in 0..a.case.builds().min(b.case.builds()) {
        for id in 0..2 {
            let x = storage::image(a, id, g)?;
            let y = storage::image(b, id, g)?;
            if x.peak_bytes != y.peak_bytes {
                return Ok(false);
            }
        }
    }
    Ok(a.totals.iter().zip(&b.totals).all(|(p, q)| {
        let wasted = |s: &Sample| s.case.builds().saturating_sub(s.case.releases());
        p.projection_growth.cmp(&q.projection_growth) == wasted(a).cmp(&wasted(b))
    }))
}

fn matched(
    rows: &[Row<'_>],
    shape: Shape,
    baseline: Schedule,
    challenger: Schedule,
) -> Result<Value> {
    let mut results = [0; 5];
    let mut first = [0; 2];
    let mut wins = [0; 2];
    for group in rows
        .as_chunks::<{ wave::PATHS.len() }>()
        .0
        .iter()
        .filter(|g| g[0].0.case.shape == shape)
    {
        let locate = |path| {
            group
                .iter()
                .position(|(s, _)| s.case.path == path)
                .ok_or_else(|| bad("unpaired window"))
        };
        let (i, j) = (locate(baseline)?, locate(challenger)?);
        let ((a, x), (b, y)) = (&group[i], &group[j]);
        require(
            a.case.repeat == b.case.repeat
                && a.case.shape == b.case.shape
                && a.cuts == b.cuts
                && a.reopened_head == b.reopened_head
                && a.retry == b.retry
                && x.useful == y.useful
                && a.steps.iter().zip(&b.steps).all(|(p, q)| {
                    p.tip == q.tip && p.delivered == q.delivered && p.decisions == q.decisions
                })
                && equivalent_storage(a, b)?,
            "paired history or serving work differs",
        )?;
        let order = usize::from(i > j);
        first[order] += 1;
        wins[order] += usize::from(elapsed(b) < elapsed(a));
        for (score, better) in results.iter_mut().zip([
            b.steps[0].ack_ns - b.start_ns < a.steps[0].ack_ns - a.start_ns,
            ack(b) < ack(a),
            elapsed(b) < elapsed(a),
            y.release < x.release,
            y.application < x.application,
        ]) {
            *score += usize::from(better);
        }
    }
    require(first == [5, 5], "unbalanced paired schedule")?;
    Ok(
        json!({"shape":shape,"control":baseline,"candidate":challenger,"count":first.iter().sum::<usize>(),
        "first_ack_wins":results[0],"last_ack_wins":results[1],"drained_wins":results[2],
        "release_wins":results[3],"application_wins":results[4],"drained_control_first":wins[0],"drained_candidate_first":wins[1]}),
    )
}

pub(super) fn compare(rows: &[Row<'_>]) -> Result<Value> {
    let mut prices = vec![];
    let mut pairs = vec![];
    for shape in wave::SHAPES {
        for path in wave::PATHS {
            let group = rows
                .iter()
                .filter(|(s, _)| s.case.shape == shape && s.case.path == path)
                .collect::<Vec<_>>();
            prices.push(metrics(
                Case {
                    repeat: 0,
                    path,
                    shape,
                },
                &group,
            )?);
        }
        for (a, b) in [
            (InlineSeal, Single),
            (InlineSeal, Ahead),
            (InlineSeal, SingleDrain),
            (InlineSeal, AheadDrain),
            (Single, Ahead),
            (SingleDrain, AheadDrain),
            (Single, SingleDrain),
            (Ahead, AheadDrain),
        ] {
            pairs.push(matched(rows, shape, a, b)?);
        }
    }
    let sum = |f: fn(&Sample, &Bill) -> u64| rows.iter().map(|(s, b)| f(s, b)).sum::<u64>();
    Ok(json!({
        "schema":"qoredb-goals/verify-wave/v1","verified":true,"qualification":"none",
        "samples":rows.len(),"decisions":sum(|s,_|(s.steps.len()*WIDTH) as u64),
        "exchanges":sum(|_,b|b.packets),"prefixes":sum(|s,_|s.cuts.len() as u64),
        "witness_checks":sum(|s,_|2*s.steps.len() as u64),"witness_bytes":sum(|_,b|b.witness_bytes),
        "folds":sum(|s,_|s.totals.iter().map(|p|p.folds).sum()),
        "seals":sum(|s,_|s.totals.iter().map(|p|p.seals).sum()),
        "owner_commits":sum(|s,b|s.totals.iter().map(|p|p.owner_commits).sum::<u64>()+2*b.abandoned),
        "catalog_commits":sum(|s,b|s.totals.iter().map(|p|p.catalog_commits).sum::<u64>()+b.abandoned),
        "catalogs":sum(|s,_|s.copies.len() as u64),"clones":sum(|_,b|b.clones),
        "abandoned":sum(|_,b|b.abandoned),"comparisons":prices,"pairs":pairs,
        "assumptions":["Generated local histories. Two cooperating voters; not independent storage, sites or steady load.",
        "Each window pays for approval and majority application. 100 MB/s, 20% reserve; no actual work removed.",
        "Free ledger removes exclusive commit time only. Free decisions retains the busiest private worker or the inline post-read flush calls.",
        "Offer floor keeps installation and late caller work, with per-window barriers for single offers. Inline installation includes proof flush.",
        "Catalog length and block charges include retained files before the final live handle closes. Shared blocks are not subtracted.",
        "Overlap is the larger per-voter sum, not an additive wall-time saving. Metadata, timings and filesystem counters are observations, not attested."]
    }))
}
