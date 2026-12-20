use super::*;
use data::Arm;

#[derive(Clone, Copy)]
struct Entry {
    window: layout::Window,
    construct: u64,
    feature: u64,
    encode: u64,
}

fn entry(base: &layout::Row, s: &life::Sample, x: &data::Extra, g: usize) -> Entry {
    let construct = s
        .base
        .voters
        .iter()
        .map(|v| {
            let t = &v[g];
            t.stage_ns + t.bind_ns + t.activate_ns
        })
        .max()
        .unwrap_or(0);
    let slower = |field: fn(&data::Build) -> u64| {
        x.builds
            .as_ref()
            .map_or(0, |b| field(&b[0][g]).max(field(&b[1][g])))
    };
    Entry {
        window: base.windows[g],
        construct,
        feature: slower(|t| t.feature_ns),
        encode: slower(|t| t.encode_ns),
    }
}

fn stats(entries: &[Entry]) -> Value {
    let med = |f: fn(&Entry) -> u64| median(&mut entries.iter().map(f).collect::<Vec<_>>());
    json!({"n":entries.len(),"budget_ns":entries[0].window.budget_ns,
        "stage_ns":med(|e|e.window.stage_ns),"bind_ns":med(|e|e.window.bind_ns),
        "activate_ns":med(|e|e.window.activate_ns),"construct_ns":med(|e|e.construct),
        "feature_ns":med(|e|e.feature),"encode_ns":med(|e|e.encode),
        "view_ns":med(|e|e.window.view_ns),"local_view_ns":med(|e|e.window.local_view_ns),
        "observe_ns":med(|e|e.window.observe_ns),"follow_ns":med(|e|e.window.follow_ns),
        "ack_ns":med(|e|e.window.ack_ns),"through_read_ns":med(|e|e.window.through_read_ns),
        "complete_ns":med(|e|e.window.complete_ns),
        "min_build_ns":entries.iter().map(|e|e.construct).min(),
        "build_fits":entries.iter().filter(|e|e.construct<=e.window.budget_ns).count(),
        "complete_fits":entries.iter().filter(|e|e.window.complete_ns<=e.window.budget_ns).count()})
}

fn group(
    mode: &str,
    rows: &[lifecycle::Row],
    samples: &[life::Sample],
    extras: &[data::Extra],
) -> Result<Value> {
    let mut order = [[0; 8]; 8];
    let mut wins = [[0usize; 5]; 8];
    let mut arms = vec![];
    let mut best = 0;
    for (idx, arm) in data::ARMS.into_iter().enumerate() {
        let mut first = vec![];
        let mut later = vec![];
        let mut searches = vec![];
        for (block, variants) in extras.as_chunks::<8>().0.iter().enumerate() {
            let start = block * 8;
            if rows[start].base.mode != mode {
                continue;
            }
            let at = |which: Arm| {
                variants
                    .iter()
                    .position(|v| v.arm == which)
                    .ok_or_else(|| bad("missing causal treatment"))
            };
            let pos = at(arm)?;
            order[idx][pos] += 1;
            let i = start + pos;
            let j = start
                + at(if arm.early() {
                    data::ARMS[idx - 1]
                } else {
                    Arm::View
                })?;
            let at_window = |i: usize, g: usize| entry(&rows[i].base, &samples[i], &extras[i], g);
            first.push(at_window(i, 0));
            searches.extend(extras[i].current_ns);
            for g in [1, 2] {
                let a = at_window(i, g);
                let b = at_window(j, g);
                later.push(a);
                for (k, win) in [
                    a.window.stage_ns < b.window.stage_ns,
                    a.window.bind_ns < b.window.bind_ns,
                    a.construct < b.construct,
                    a.window.through_read_ns < b.window.through_read_ns,
                    a.window.complete_ns < b.window.complete_ns,
                ]
                .into_iter()
                .enumerate()
                {
                    wins[idx][k] += usize::from(win);
                }
                if idx == 0 {
                    best += usize::from(
                        (start..start + 8)
                            .any(|n| rows[n].base.windows[g].complete_ns <= a.window.budget_ns),
                    );
                }
            }
        }
        require(
            first.len() == 8 && later.len() == 16 && order[idx] == [1; 8],
            "unbalanced causal order",
        )?;
        arms.push(
            json!({"arm":arm,"first":stats(&first),"later":stats(&later),
            "current_ns":median(&mut searches),"wins":wins[idx]}),
        );
    }
    Ok(json!({"mode":mode,"arms":arms,"best_later_fits":best}))
}

pub(super) fn summarize(
    rows: &[lifecycle::Row],
    samples: &[life::Sample],
    extras: &[data::Extra],
) -> Result<Value> {
    let groups = ["guarded", "reply", "pending"]
        .map(|mode| group(mode, rows, samples, extras))
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    let mut charges = vec![];
    for arm in data::ARMS {
        let builds = extras
            .iter()
            .filter(|x| x.arm == arm)
            .filter_map(|x| x.builds.as_ref())
            .flatten()
            .flatten()
            .collect::<Vec<_>>();
        require(
            builds.len() == if arm.policy().is_some() { 144 } else { 0 },
            "incomplete build charges",
        )?;
        let sum = |f: fn(&data::Build) -> u64| builds.iter().map(|b| f(b)).sum::<u64>();
        charges.push(
            json!({"arm":arm,"records":builds.len(),"transcript_bytes":sum(|b|b.transcript_bytes),
            "reparsed_bytes":sum(|b|b.reparsed_bytes),"feature_bytes":sum(|b|b.feature_bytes),
            "feature_tokens":sum(|b|b.feature_tokens),"discarded_bytes":sum(|b|b.discarded_bytes),
            "discarded_tokens":sum(|b|b.discarded_tokens),"packed_bytes":sum(|b|b.packed_bytes),
            "frame_bytes":sum(|b|b.frame_bytes)}),
        );
    }
    let windows = || rows.iter().flat_map(|r| &r.base.windows);
    let n = windows().count();
    Ok(
        json!({"histories":rows.len(),"windows":n,"jobs":windows().map(|w|w.jobs).sum::<u64>(),
        "rounds":windows().map(|w|w.rounds).sum::<u64>(),"prefixes":rows.len()*25,"reopened_values":16*n,
        "voter_marks":2*n,"current_probes":rows.len()*2,"reopened_probes":rows.len()*6,
        "native_queries":extras.iter().flat_map(|x|x.queries).sum::<u64>(),
        "live_fits":windows().filter(|w|w.complete_ns<=w.budget_ns).count(),
        "charges":charges,"groups":groups,"win_order":["stage","bind","construct","through_read","complete"],
        "controls":"Early versus matched late, all other arms versus View."}),
    )
}
