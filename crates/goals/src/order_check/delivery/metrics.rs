use super::*;

pub(super) fn screen(
    space: &Value,
    w: &Cost,
    path: Arm,
    mode: &str,
    g: usize,
) -> Result<[bool; 2]> {
    let arm = if path == Arm::Push { "push" } else { "fetch" };
    let family = if mode == "guarded" {
        "Guarded"
    } else {
        "Reply"
    };
    let label = format!("{family}:{g}");
    let row = space["rows"]
        .as_array()
        .and_then(|rs| {
            rs.iter().find(|r| {
                r["g"] == 100
                    && r["arm"] == arm
                    && r["pending"] == (mode == "pending")
                    && r["late"] == (path != Arm::FetchEarly)
                    && r["label"] == label
            })
        })
        .ok_or_else(|| bad("missing delivery price"))?;
    require(
        row["checks"] == w.checks && row["budget"] == w.budget_ns && row["count"] == 1,
        "delivery budget changed",
    )?;
    let fixed = number(row, "caller")?
        + number(row, "local")?
        + number(row, "wire_ns")?
        + 1000 * number(row, "turns")?
        + w.offer_codec_ns
        + w.confirmation_codec_ns;
    Ok([16000, 32000].map(|step| fixed + step <= w.budget_ns))
}

fn arm_summary(samples: &[&Row], arm: Arm) -> Result<Value> {
    let selected = samples
        .iter()
        .copied()
        .filter(|s| s.arm == arm)
        .collect::<Vec<_>>();
    require(selected.len() == 4, "missing matched delivery arm")?;
    let early = selected.iter().map(|r| r.windows[0]).collect::<Vec<_>>();
    let later = selected
        .iter()
        .flat_map(|r| r.windows[1..].iter().copied())
        .collect::<Vec<_>>();
    let windows = |ws: &[Cost]| {
        let med = |f: fn(&Cost) -> u64| median(&mut ws.iter().map(f).collect::<Vec<_>>());
        let fits = if arm == Arm::Resident {
            None
        } else {
            Some([0, 1].map(|i| {
                ws.iter()
                    .filter(|w| w.optimistic_codec_fits.is_some_and(|v| v[i]))
                    .count()
            }))
        };
        json!({
            "windows":ws.len(),"rounds":ws[0].rounds,"budget_ns":ws[0].budget_ns,
            "median_logical_remote_bytes":med(|w|w.logical_remote_bytes),"median_remote_bytes":med(|w|w.remote_bytes),
            "median_body_bytes":med(|w|w.body_bytes),"median_offer_ns":med(|w|w.offer_ns),
            "median_confirmation_ns":med(|w|w.confirmation_ns),"median_offer_codec_ns":med(|w|w.offer_codec_ns),
            "median_confirmation_codec_ns":med(|w|w.confirmation_codec_ns),
            "median_outside_ns":med(|w|w.outside_ns),"median_ack_ns":med(|w|w.ack_ns),
            "median_complete_ns":med(|w|w.complete_ns),
            "min_offer_codec_ns":ws.iter().map(|w|w.offer_codec_ns).min(),
            "optimistic_codec_fits":fits,
            "live_fits":ws.iter().filter(|w| w.complete_ns<=w.budget_ns).count()
        })
    };
    Ok(
        json!({"arm":arm,"first":windows(&early),"later":windows(&later),
        "median_cpu_ns":median(&mut selected.iter().map(|r|r.cpu_ns).collect::<Vec<_>>())}),
    )
}

fn paired(samples: &[&Row]) -> Result<Value> {
    let mut wins = [0; 3];
    let mut optimistic = 0;
    let mut ranks = [[0; 4]; 4];
    let mut n = 0;
    for chunk in samples.as_chunks::<4>().0 {
        let mut ordered = vec![];
        for (i, arm) in data::PATHS.iter().enumerate() {
            let pos = chunk
                .iter()
                .position(|s| s.arm == *arm)
                .ok_or_else(|| bad("unpaired delivery arm"))?;
            ranks[i][pos] += 1;
            ordered.push(chunk[pos]);
        }
        for (g, base) in ordered[0].windows.iter().enumerate() {
            let [push, early, late] = std::array::from_fn(|i| ordered[i + 1].windows[g]);
            require(
                push.body_bytes == late.body_bytes
                    && push.body_bytes == early.body_bytes
                    && late.remote_bytes == push.remote_bytes + 416
                    && early.remote_bytes + push.body_bytes == push.remote_bytes + 208
                    && [push, early, late]
                        .iter()
                        .all(|w| w.logical_remote_bytes == base.logical_remote_bytes),
                "unexplained physical delivery byte difference",
            )?;
            if g == 0 {
                continue;
            }
            wins[0] += usize::from(push.complete_ns < base.complete_ns);
            wins[1] += usize::from(early.complete_ns < push.complete_ns);
            wins[2] += usize::from(late.complete_ns < push.complete_ns);
            optimistic += usize::from(
                [push, early, late]
                    .iter()
                    .any(|w| w.optimistic_codec_fits.is_some_and(|p| p[0])),
            );
            n += 1;
        }
    }
    require(
        n == 8 && ranks == [[1; 4]; 4],
        "unbalanced delivery schedule",
    )?;
    Ok(json!({"later_pairs":n,"live_wins":wins,"oracle_codec_fits_at_16us":optimistic}))
}

pub(super) fn summarize(rows: &[Row]) -> Result<Value> {
    let mut groups = vec![];
    for mode in ["guarded", "reply", "pending"] {
        let samples = rows.iter().filter(|s| s.mode == mode).collect::<Vec<_>>();
        require(samples.len() == 16, "delivery mode count")?;
        let arms = data::PATHS
            .into_iter()
            .map(|arm| arm_summary(&samples, arm))
            .collect::<Result<Vec<_>>>()?;
        groups.push(json!({"mode":mode,"arms":arms,"paired":paired(&samples)?}));
    }
    let windows = || rows.iter().flat_map(|r| &r.windows);
    Ok(json!({
        "histories":rows.len(),"windows":windows().count(),
        "rounds":windows().map(|w|w.rounds).sum::<u64>(),
        "attempts":windows().map(|w|w.attempts).sum::<u64>(),
        "compact_rounds":windows().map(|w|w.compact).sum::<u64>(),
        "bodies":windows().filter(|w|w.body_bytes>0).count(),
        "prefixes":rows.len()*25,"retry_positions":rows.len()*24,
        "live_fits":windows().filter(|w|w.complete_ns<=w.budget_ns).count(),
        "codec_step_ns":[16000,32000],"win_order":["push_vs_resident","early_vs_push","late_vs_push"],
        "modes":groups
    }))
}
