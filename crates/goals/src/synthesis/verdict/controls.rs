use super::*;

#[derive(Debug, Serialize)]
pub struct Control {
    pub name: String,
    pub depth: Option<usize>,
    pub evaluations: usize,
    pub table: Option<Work>,
}

impl Control {
    fn direct(name: &str, depth: usize, evaluations: usize) -> Self {
        Self {
            name: name.into(),
            depth: Some(depth),
            evaluations,
            table: None,
        }
    }
    fn compiled(name: String, depth: Option<usize>, work: Work) -> Self {
        Self {
            name,
            depth,
            evaluations: work.evaluations,
            table: Some(work),
        }
    }
    fn eligible(&self, n: usize) -> Option<usize> {
        self.depth
            .filter(|_| self.table.is_none() || self.evaluations <= 8 * n)
    }
}

#[derive(Debug, Serialize)]
pub struct Comparison {
    pub candidate: Report,
    pub controls: Vec<Control>,
    pub tree_depth: Option<usize>,
    pub best_control: usize,
    pub separated: bool,
}

fn skip(g: &Graph) -> (u64, Control) {
    let mut remaining = below(g.parents.len()) & !g.denied;
    let mut wins = 0u64;
    while remaining != 0 {
        let next = remaining.trailing_zeros() as usize;
        wins |= 1 << next;
        remaining &= !((1 << next) | g.invalidates[next]);
    }
    let steps = wins.count_ones() as usize;
    (wins, Control::direct("skip", steps, steps))
}

fn peel(g: &Graph) -> (u64, Control) {
    let mut remaining = below(g.parents.len()) & !g.denied;
    let (mut wins, mut rounds, mut tests) = (0, 0, 0);
    while remaining != 0 {
        let mut remove = 0;
        for i in slots(remaining) {
            tests += 1;
            if g.parents[i] & remaining == 0 {
                wins |= 1 << i;
                remove |= (1 << i) | g.invalidates[i];
            }
        }
        remaining &= !remove;
        rounds += 1;
    }
    (wins, Control::direct("peel", rounds, tests))
}

// Specialised scan: two continuations, conditioned on the last bit of the left half.
fn path(g: &Graph, start: usize, end: usize) -> [u64; 2] {
    if end - start == 1 {
        return [(1 << start) & !g.denied, 0];
    }
    let mid = start + (end - start) / 2;
    let left = path(g, start, mid);
    let right = path(g, mid, end);
    left.map(|a| a | right[((a >> (mid - 1)) & 1) as usize])
}

fn chunked(g: &Graph, k: usize) -> Result<(u64, Control)> {
    let n = g.parents.len();
    let mut work = Work::default();
    let name = format!("chunks_{k}");
    let mut chunks = Vec::new();
    for start in (0..n).step_by(k) {
        let Some(chunk) = table(g, start, (start + k).min(n), false, &mut work)? else {
            work.evaluations += n;
            return Ok((
                g.ordered(0, n, 0).accepted,
                Control::compiled(name, None, work),
            ));
        };
        chunks.push(chunk);
    }
    let mut result = Effect::default();
    let depth = k + chunks.len() - 1;
    for chunk in chunks {
        let next = chunk.lookup(result.blocks, &mut work)?;
        result.accepted |= next.accepted;
        result.blocks |= next.blocks;
    }
    Ok((result.accepted, Control::compiled(name, Some(depth), work)))
}

/// Depth counts ideal dependent decisions or lookups with topology and
/// signature directories available. No equivalence to elapsed time is assumed.
pub fn compare(requests: &[Request], head: u64) -> Result<Comparison> {
    let g = Graph::new(requests)?;
    let candidate = evaluate(&g, requests, head)?;
    let n = requests.len();
    let levels = n.next_power_of_two().ilog2() as usize;
    let mut runs = vec![
        (
            g.ordered(0, n, 0).accepted,
            Control::direct("ordered", n, n),
        ),
        skip(&g),
        peel(&g),
    ];
    if g.parents
        .iter()
        .enumerate()
        .all(|(i, &p)| p == if i == 0 { 0 } else { 1 << (i - 1) })
    {
        runs.push((
            path(&g, 0, n)[0],
            Control::direct("path_scan", levels + 1, 2 * (2 * n - 1)),
        ));
    }
    for k in [2, 4, 8, 16] {
        if k <= n {
            runs.push(chunked(&g, k)?);
        }
    }
    let mut controls = vec![];
    let mut best_control = n;
    for (accepted, cost) in runs {
        if accepted != candidate.accepted {
            return Err(invalid("ordered decision controls disagree"));
        }
        if let Some(depth) = cost.eligible(n) {
            best_control = best_control.min(depth);
        }
        controls.push(cost);
    }
    let tree_depth = (!candidate.fallback).then_some(1 + 2 * levels);
    let separated =
        candidate.work.evaluations <= 8 * n && tree_depth.is_some_and(|d| d < best_control);
    Ok(Comparison {
        candidate,
        controls,
        tree_depth,
        best_control,
        separated,
    })
}
