use super::{
    graph::Graph,
    surface::{Mode, Quote, Surface},
    trials::Trial,
    *,
};

#[derive(Serialize)]
struct Price {
    code: Code,
    wire: u64,
    quote: Quote,
    backup: bool,
    graph_sha256: String,
}

fn winners(prices: &[Price], independent_backup: bool) -> Result<Vec<Value>> {
    (0..3)
        .map(|family| {
            let eligible = prices
                .iter()
                .filter(|p| p.code[0] == family && (!independent_backup || p.backup));
            let best = eligible
                .clone()
                .max_by_key(|p| (p.quote.margin_ns, std::cmp::Reverse(p.code)))
                .ok_or_else(|| GoalError::Invalid("missing protection family".into()))?;
            let fit = eligible.clone().filter(|p| p.quote.fits != 0).count();
            let ties = eligible
                .clone()
                .filter(|p| p.quote.margin_ns == best.quote.margin_ns)
                .count();
            Ok(
                json!({"code":best.code,"margin_ns":best.quote.margin_ns,"fits":best.quote.fits,
            "wire":best.wire,"eligible":eligible.count(),"priced":fit,"ties":ties}),
            )
        })
        .collect()
}

pub(super) fn evaluate(surface: &mut Surface<'_>, trials: &[Trial]) -> Result<(Value, Value)> {
    let mut profiles = vec![];
    let mut rankings = vec![];
    let mut feasible = BTreeSet::new();
    let mut fallback = BTreeSet::new();
    let mut ceilings = Vec::new();
    for ns in [100, 200] {
        for lanes in [1, 2] {
            for independent in [false, true] {
                let mode = Mode {
                    ns,
                    lanes,
                    independent,
                };
                let mut prices = vec![];
                let mut covered = 0;
                for t in trials {
                    let g = Graph::compile(parse(t.code)?, lanes, independent)?;
                    let quote = surface.quote(&g, mode, &t.demands)?;
                    if quote.fits != 0 {
                        feasible.insert(t.code);
                        if t.waits == 0 {
                            fallback.insert(t.code);
                            covered += 1;
                        }
                    }
                    prices.push(Price {
                        code: t.code,
                        wire: g.wire(),
                        quote,
                        backup: t.waits == 0,
                        graph_sha256: digest_of(&g)?,
                    });
                }
                let normal = winners(&prices, false)?;
                let backup = winners(&prices, true)?;
                let fit = prices.iter().filter(|p| p.quote.fits != 0).count();
                let structures = |funded: bool| {
                    prices
                        .iter()
                        .filter(|p| !funded || p.quote.fits > 0)
                        .map(|p| &p.graph_sha256)
                        .collect::<BTreeSet<_>>()
                        .len()
                };
                let ceiling = prices
                    .iter()
                    .filter_map(|p| p.quote.vote_limit_ns)
                    .max()
                    .ok_or_else(|| GoalError::Invalid("no feasible protected service".into()))?;
                ceilings.push(ceiling);
                rankings.push(json!({"mode":mode,"priced":fit,"priced_backup":covered,
                    "operation_graphs":structures(false),"priced_graphs":structures(true),
                    "normal":normal,"independent_backup":backup,"vote_ceiling_ns":ceiling}));
                profiles.push(json!({"mode":mode,"prices":prices}));
            }
        }
    }
    let summary = json!({
        "profiles":rankings,"priced_recipes":feasible.len(),"priced_backup":fallback.len(),
        "vote_ceiling_ns":ceilings.into_iter().max(),
        "priced_correlated":0,"recipes":trials.len(),
        "independent_backup":trials.iter().filter(|t|t.waits==0).count(),
        "trials":trials.iter().map(|t|t.trials).sum::<u64>(),
        "fenced":trials.iter().map(|t|t.fenced).sum::<u64>(),
        "crash_cuts":trials.iter().map(|t|t.cuts).sum::<usize>(),
        "input_races":trials.iter().map(|t|t.races).sum::<usize>(),
        "independent_recovered":trials.iter().map(|t|t.independent).sum::<usize>(),
        "independent_waits":trials.iter().map(|t|t.waits).sum::<usize>(),
        "correlated_waits":trials.iter().map(|t|t.correlated_waits).sum::<usize>(),
        "implementation_admitted":false,"learned_search_run":false
    });
    Ok((summary, Value::Array(profiles)))
}
