use super::*;
use data::{ARMS, Arm};
use order::online::Path as Serving;

fn window_stats(windows: &[Window]) -> Value {
    let med = |f: fn(&Window) -> u64| median(&mut windows.iter().map(f).collect::<Vec<_>>());
    json!({
        "windows":windows.len(),"budget_ns":windows[0].budget_ns,"rounds":windows[0].rounds,
        "grants":windows[0].grants,"local_views":windows[0].local_views,
        "remote_bytes":med(|w|w.remote_bytes),"frame_bytes":med(|w|w.frame_bytes),
        "view_ns":med(|w|w.view_ns),"local_view_ns":med(|w|w.local_view_ns),
        "min_view_ns":windows.iter().map(|w|w.view_ns).min(),
        "observe_ns":med(|w|w.observe_ns),"follow_ns":med(|w|w.follow_ns),
        "stage_ns":med(|w|w.stage_ns),"bind_ns":med(|w|w.bind_ns),"activate_ns":med(|w|w.activate_ns),
        "prepare_ns":med(|w|w.prepare_ns),"ack_ns":med(|w|w.ack_ns),
        "through_read_ns":med(|w|w.through_read_ns),"drain_ns":med(|w|w.drain_ns),
        "complete_ns":med(|w|w.complete_ns),
        "view_fits":windows.iter().filter(|w|w.view_ns<=w.budget_ns).count(),
        "live_fits":windows.iter().filter(|w|w.complete_ns<=w.budget_ns).count()
    })
}

fn compare(rows: &[Row], mode: &str, path: Serving) -> Result<Value> {
    let mut arms = vec![];
    let mut first = [[0; 4]; 4];
    let mut best = 0;
    let mut best_view = 0;
    let mut wins = [[0; 5]; 4];
    let mut blocks = 0;
    for block in rows
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|b| b[0].mode == mode && b[0].case.path == path)
    {
        let mut ordered = Vec::with_capacity(4);
        for (i, arm) in ARMS.iter().enumerate() {
            let pos = block
                .iter()
                .position(|r| r.case.arm == *arm)
                .ok_or_else(|| bad("missing treatment"))?;
            first[i][pos] += 1;
            ordered.push(&block[pos]);
        }
        blocks += 1;
        for g in [1, 2] {
            let base = ordered[0].windows[g];
            for (idx, s) in ordered.iter().enumerate() {
                let w = s.windows[g];
                for (p, win) in [
                    w.view_ns < base.view_ns,
                    w.prepare_ns < base.prepare_ns,
                    w.frame_bytes < base.frame_bytes,
                    w.through_read_ns < base.through_read_ns,
                    w.complete_ns < base.complete_ns,
                ]
                .into_iter()
                .enumerate()
                {
                    wins[idx][p] += usize::from(win);
                }
            }
            best += usize::from(
                ordered
                    .iter()
                    .any(|s| s.windows[g].complete_ns <= base.budget_ns),
            );
            best_view += usize::from(
                ordered
                    .iter()
                    .any(|s| s.windows[g].view_ns <= base.budget_ns),
            );
        }
    }
    require(
        first == [[1; 4]; 4] && blocks == 4,
        "unbalanced layout rotation",
    )?;
    for (i, arm) in ARMS.into_iter().enumerate() {
        let selected = rows
            .iter()
            .filter(|r| r.case.path == path && r.mode == mode && r.case.arm == arm)
            .collect::<Vec<_>>();
        require(selected.len() == 4, "unmatched layout arm")?;
        let first = selected.iter().map(|r| r.windows[0]).collect::<Vec<_>>();
        let later = selected
            .iter()
            .flat_map(|r| r.windows[1..].iter().copied())
            .collect::<Vec<_>>();
        let med =
            |f: fn(&Row) -> u64| median(&mut selected.iter().map(|s| f(s)).collect::<Vec<_>>());
        arms.push(
            json!({"arm":arm,"first":window_stats(&first),"later":window_stats(&later),
            "input_bytes":med(|s|s.input_bytes),"payload_bytes":med(|s|s.payload_bytes),
            "ledger_bytes":med(|s|s.ledger_bytes),"ledger_growth":med(|s|s.ledger_growth),
            "projection_growth":med(|s|s.projection_growth),"cpu_ns":med(|s|s.cpu_ns),
            "reopen_ns":med(|s|s.reopen_ns),"audit_ns":med(|s|s.audit_ns),
            "vs_base":if arm==Arm::Base{None}else{Some(wins[i])}}),
        );
    }
    Ok(json!({"mode":mode,"path":path,"arms":arms,"later_pairs":8,
        "best_live_fits":best,"best_view_fits":best_view}))
}

pub(super) fn summarize(rows: &[Row]) -> Result<Value> {
    let mut groups = vec![];
    for mode in ["guarded", "reply", "pending"] {
        for path in [Serving::View, Serving::Index] {
            groups.push(compare(rows, mode, path)?);
        }
    }
    for guarded in [true, false] {
        let mut chosen = rows.iter().filter(|r| (r.mode == "guarded") == guarded);
        let base = chosen.next().ok_or_else(|| bad("lost caller"))?;
        require(
            chosen.all(|r| {
                r.tip == base.tip
                    && r.records == base.records
                    && r.input_sha256 == base.input_sha256
                    && r.input_bytes == base.input_bytes
            }),
            "layout changed the selected inputs or history",
        )?;
    }
    let windows = || rows.iter().flat_map(|s| &s.windows);
    Ok(json!({"histories":rows.len(),"windows":windows().count(),
        "records":windows().count()*2,"reopened_values":windows().count()*16,
        "retry_positions":windows().count()*8,"prefixes":rows.len()*25,
        "grants":windows().map(|w|w.grants).sum::<u64>(),
        "local_views":windows().map(|w|w.local_views).sum::<u64>(),
        "rounds":windows().map(|w|w.rounds).sum::<u64>(),"jobs":windows().map(|w|w.jobs).sum::<u64>(),
        "live_fits":windows().filter(|w|w.complete_ns<=w.budget_ns).count(),
        "win_order":["view","prepare","frame_bytes","through_read","complete"],"groups":groups}))
}
