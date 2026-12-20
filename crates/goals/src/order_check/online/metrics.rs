use super::*;
use data::Path::{Index, View};

impl Window {
    fn build(&self) -> u64 {
        self.stage_ns + self.bind_ns + self.activate_ns
    }
    fn reads(&self) -> u64 {
        self.observe_ns + self.follow_ns
    }
}

fn stats(windows: &[Window]) -> Value {
    let med = |f: fn(&Window) -> u64| median(&mut windows.iter().map(f).collect::<Vec<_>>());
    json!({
        "windows":windows.len(),"budget_ns":windows[0].budget_ns,
        "median_stage_ns":med(|w|w.stage_ns),"median_bind_ns":med(|w|w.bind_ns),
        "median_activate_ns":med(|w|w.activate_ns),"median_build_ns":med(Window::build),
        "min_build_ns":windows.iter().map(Window::build).min(),
        "median_observe_ns":med(|w|w.observe_ns),"median_follow_ns":med(|w|w.follow_ns),
        "median_data_ns":med(Window::reads),"median_local_calls_ns":med(|w|w.local_calls_ns),
        "median_outside_rounds_ns":med(|w|w.outside_rounds_ns),
        "median_ack_ns":med(|w|w.through_ack_ns),"median_read_ns":med(|w|w.through_read_ns),
        "median_drain_ns":med(|w|w.drain_ns),"median_complete_ns":med(|w|w.complete_ns),
        "build_fits":windows.iter().filter(|w|w.build()<=w.budget_ns).count(),
        "data_fits":windows.iter().filter(|w|w.reads()<=w.budget_ns).count(),
        "live_fits":windows.iter().filter(|w|w.complete_ns<=w.budget_ns).count()
    })
}

fn mode(rows: &[Row], name: &str) -> Result<Value> {
    let mut arms = vec![];
    for path in [View, Index] {
        let chosen = rows
            .iter()
            .filter(|r| r.mode == name && r.path == path)
            .collect::<Vec<_>>();
        require(chosen.len() == 6, "missing online comparison arm")?;
        let first = chosen.iter().map(|r| r.windows[0]).collect::<Vec<_>>();
        let later = chosen
            .iter()
            .flat_map(|r| r.windows[1..].iter().copied())
            .collect::<Vec<_>>();
        let med = |f: fn(&Row) -> u64| median(&mut chosen.iter().map(|r| f(r)).collect::<Vec<_>>());
        arms.push(
            json!({"path":path,"first":stats(&first),"later":stats(&later),
            "median_cpu_ns":med(|r|r.cpu_ns),"median_reopen_ns":med(|r|r.reopen_ns)}),
        );
    }
    let mut first = [0; 2];
    let mut wins = [0; 5];
    let mut ideal = 0;
    let mut ideal_no_rounds = 0;
    for pair in rows.as_chunks::<2>().0.iter().filter(|p| p[0].mode == name) {
        let i = usize::from(pair[0].path == View);
        first[i] += 1;
        for g in [1, 2] {
            let (a, b) = (pair[1 - i].windows[g], pair[i].windows[g]);
            require(
                a.budget_ns == b.budget_ns && a.remote_bytes == b.remote_bytes,
                "unmatched online workload",
            )?;
            for (k, faster) in [
                b.observe_ns < a.observe_ns,
                b.follow_ns < a.follow_ns,
                b.reads() < a.reads(),
                b.through_read_ns < a.through_read_ns,
                b.complete_ns < a.complete_ns,
            ]
            .into_iter()
            .enumerate()
            {
                wins[k] += usize::from(faster);
            }
            ideal += usize::from(a.complete_ns.min(b.complete_ns) <= a.budget_ns);
            ideal_no_rounds +=
                usize::from(a.outside_rounds_ns.min(b.outside_rounds_ns) <= a.budget_ns);
        }
    }
    require(first == [3, 3], "unbalanced online order")?;
    Ok(
        json!({"mode":name,"arms":arms,"first_index_view":first,"index_wins":wins,
        "pairs":12,"best_live_fits":ideal,"best_outside_rounds_fits":ideal_no_rounds}),
    )
}

pub(super) fn summarize(rows: &[Row]) -> Result<Value> {
    let all = || rows.iter().flat_map(|r| &r.windows);
    let modes = ["guarded", "reply", "pending"]
        .map(|name| mode(rows, name))
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"histories":rows.len(),"windows":all().count(),"compared_records":all().count()*2,
        "record_bytes_both_voters":all().map(|w|w.record_bytes*2).sum::<u64>(),
        "prefixes":rows.len()*25,"retry_positions":rows.len()*24,
        "rounds":all().map(|w|w.rounds).sum::<u64>(),"attempts":all().map(|w|w.jobs).sum::<u64>(),
        "direct_points":all().filter(|w|w.direct_point_bytes>0).count(),
        "direct_follows":all().filter(|w|w.direct_feed_bytes>0).count(),
        "direct_point_bytes":all().map(|w|w.direct_point_bytes).sum::<u64>(),
        "direct_feed_bytes":all().map(|w|w.direct_feed_bytes).sum::<u64>(),
        "live_fits":all().filter(|w|w.complete_ns<=w.budget_ns).count(),
        "win_order":["observe","follow","data","through_read","complete"],"modes":modes}),
    )
}
