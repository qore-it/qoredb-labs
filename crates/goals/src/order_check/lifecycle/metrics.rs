use super::*;

fn stats(rows: &[&Row], start: usize, end: usize) -> Value {
    let mut windows = vec![];
    for r in rows {
        for g in start..end {
            windows.push((&r.windows[g], &r.base.windows[g]));
        }
    }
    let med = |f: fn(&Window, &layout::Window) -> u64| {
        median(&mut windows.iter().map(|(a, b)| f(a, b)).collect::<Vec<_>>())
    };
    json!({"count":windows.len(),"budget_ns":windows[0].1.budget_ns,
        "gap_ns":med(|w,_|w.gap_ns),"sync_ns":med(|w,_|w.sync_ns),"capture_ns":med(|w,_|w.capture_ns),
        "verify_ns":med(|w,_|w.verify_ns),"drain_ns":med(|w,_|w.drain_ns),"accounting_ns":med(|w,_|w.accounting_ns),
        "through_read_ns":med(|_,b|b.through_read_ns),"complete_ns":med(|_,b|b.complete_ns),
        "ledger":med(|w,_|w.ledger),"projection":med(|w,_|w.projection),
        "block_bytes":med(|w,_|w.block_bytes),"postings":med(|w,_|w.postings),
        "frame_fits":windows.iter().filter(|(w,_)|w.frame_fit).count(),
        "live_fits":windows.iter().filter(|(_,b)|b.complete_ns<=b.budget_ns).count()})
}

fn group(rows: &[Row], mode: &str) -> Result<Value> {
    let mut arms = vec![];
    let mut rotation = [[0; 4]; 4];
    let mut wins = [[0; 3]; 4];
    let mut best = 0;
    for block in rows
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|b| b[0].base.mode == mode)
    {
        let mut ordered = vec![];
        for (i, arm) in data::ARMS.into_iter().enumerate() {
            let j = block
                .iter()
                .position(|r| r.arm == arm && r.base.mode == mode)
                .ok_or_else(|| bad("missing treatment"))?;
            rotation[i][j] += 1;
            ordered.push(&block[j]);
        }
        for g in [1, 2] {
            for (i, r) in ordered.iter().enumerate() {
                let control = ordered[if r.arm.passive { i - 1 } else { 0 }];
                let t = r.base.windows[g];
                let c = control.base.windows[g];
                wins[i][0] += usize::from(r.windows[g].gap_ns < control.windows[g].gap_ns);
                wins[i][1] += usize::from(t.through_read_ns < c.through_read_ns);
                wins[i][2] += usize::from(t.complete_ns < c.complete_ns);
            }
            best += usize::from(ordered.iter().any(|r| {
                r.windows[g].frame_fit
                    && r.base.windows[g].complete_ns <= r.base.windows[g].budget_ns
            }));
        }
    }
    require(rotation == [[1; 4]; 4], "unbalanced lifecycle schedule")?;
    for (i, arm) in data::ARMS.into_iter().enumerate() {
        let selected = rows
            .iter()
            .filter(|r| r.base.mode == mode && r.arm == arm)
            .collect::<Vec<_>>();
        let mut searches = selected
            .iter()
            .flat_map(|r| r.search_ns.into_iter().flatten())
            .collect::<Vec<_>>();
        arms.push(
            json!({"arm":arm,"first":stats(&selected,0,1),"later":stats(&selected,1,3),
            "groups":selected[0].groups,"search_ns":median(&mut searches),"later_wins":wins[i]}),
        );
    }
    Ok(json!({"mode":mode,"arms":arms,"best_joint_later":best}))
}

pub(super) fn summarize(rows: &[Row]) -> Result<Value> {
    let groups = ["guarded", "reply", "pending"]
        .map(|mode| group(rows, mode))
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    let windows = || {
        rows.iter()
            .flat_map(|r| r.windows.iter().zip(&r.base.windows))
    };
    let n = windows().count();
    let frame_fits = windows().filter(|(w, _)| w.frame_fit).count();
    let live_fits = windows()
        .filter(|(_, b)| b.complete_ns <= b.budget_ns)
        .count();
    let mut growth = vec![];
    for frontier in [false, true] {
        let samples = || {
            rows.iter()
                .filter(|r| r.arm.frontier == frontier)
                .flat_map(|r| r.windows.iter().zip(&r.base.windows))
        };
        growth.push(json!({"frontier":frontier,"projection":samples().map(|(w,_)|w.projection).sum::<u64>(),
            "max_projection":samples().map(|(w,_)|w.projection).max(),"block_bytes":samples().map(|(w,_)|w.block_bytes).sum::<u64>(),
            "ledger":samples().map(|(w,_)|w.ledger).sum::<u64>(),"max_ledger":samples().map(|(w,_)|w.ledger).max(),
            "useful":samples().map(|(_,b)|b.budget_ns/8).sum::<u64>(),"frame_fits":samples().filter(|(w,_)|w.frame_fit).count()}));
    }
    Ok(
        json!({"histories":rows.len(),"windows":n,"prefixes":rows.len()*25,"ranked_queries":rows.len()*6,
        "records":2*n,"reopened_values":16*n,"post_read_audits":2*n,"passive_marks":n,"sync_marks":n,
        "peak_buffer_bytes":windows().map(|(w,_)|w.buffer_bytes).max(),
        "jobs":windows().map(|(_,b)|b.jobs).sum::<u64>(),"rounds":windows().map(|(_,b)|b.rounds).sum::<u64>(),
        "frame_fits":frame_fits,"live_fits":live_fits,"growth":growth,
        "wins":["gap","through_read","complete"],"controls":["self","full_sync","full_sync","frontier_sync"],"groups":groups}),
    )
}
