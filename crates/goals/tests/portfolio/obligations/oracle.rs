use qoredb_goals::convergence::causal::portfolio::inventory::Row;
use qoredb_goals::tournament::{Action, Task};
use std::collections::BTreeMap;

const LEFT: [[usize; 2]; 3] = [[0, 1], [0, 2], [0, 3]];
const SUPPORT_BYTES: u128 = 2_469_986_304 + 82_332_877 + 117_618_396 + 2 * 835_584_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Expected {
    pub elapsed_ns: u64,
    pub cpu_ns: u64,
    pub extra_wire: u64,
    pub hot_bytes: u64,
    pub template_passes: u64,
}

fn ceil(a: u128, b: u128) -> u128 {
    a.div_ceil(b)
}

fn action(a: Action, keys: &mut [u8; 4]) -> u8 {
    for (i, state) in keys.iter().enumerate() {
        let bit = 1u8 << i;
        if (a.latest & bit != 0 && *state != 0) || (a.effective & bit != 0 && *state == 1) {
            return 2;
        }
    }
    let Some(write) = a.write else { return 3 };
    let k = usize::from(write);
    if a.insert && keys[k] != 0 {
        return 1;
    }
    keys[k] = 1;
    0
}

pub fn side_keys(split: usize, side: usize) -> [usize; 2] {
    if side == 0 {
        LEFT[split]
    } else {
        [[2, 3], [1, 3], [1, 2]][split]
    }
}

fn scatter(split: usize, raw: [u8; 2]) -> [u8; 4] {
    let mut state = [0u8; 4];
    for (code, keys) in raw.into_iter().zip([LEFT[split], side_keys(split, 1)]) {
        state[keys[0]] = code / 3;
        state[keys[1]] = code % 3;
    }
    state
}

fn gather(split: usize, state: [u8; 4]) -> [u8; 2] {
    [LEFT[split], side_keys(split, 1)].map(|[i, j]| state[i] * 3 + state[j])
}

fn class_codes(signatures: &[Vec<(u8, usize, usize)>]) -> Vec<usize> {
    let mut index: BTreeMap<&Vec<(u8, usize, usize)>, usize> = BTreeMap::new();
    signatures
        .iter()
        .map(|sig| {
            let next = index.len();
            *index.entry(sig).or_insert(next)
        })
        .collect()
}

fn template_passes(task: &Task, split: usize) -> u64 {
    let mut transitions = vec![vec![vec![(0u8, [0usize; 2]); 9]; 9]; task.actions.len()];
    for (ctx, &a) in task.actions.iter().enumerate() {
        for (l, row) in transitions[ctx].iter_mut().enumerate() {
            for (r, cell) in row.iter_mut().enumerate() {
                let mut state = scatter(split, [l as u8, r as u8]);
                let answer = action(a, &mut state);
                *cell = (answer, gather(split, state).map(usize::from));
            }
        }
    }
    let (mut left, mut right) = ([0usize; 9], [0usize; 9]);
    for pass in 1..=18u64 {
        let mut l_sig: Vec<Vec<(u8, usize, usize)>> =
            (0..9).map(|_| Vec::with_capacity(36)).collect();
        let mut r_sig: Vec<Vec<(u8, usize, usize)>> =
            (0..9).map(|_| Vec::with_capacity(36)).collect();
        for table in &transitions {
            for l in 0..9 {
                for r in 0..9 {
                    let (answer, next) = table[l][r];
                    let projected = (answer, left[next[0]], right[next[1]]);
                    l_sig[l].push(projected);
                    r_sig[r].push(projected);
                }
            }
        }
        let (nl, nr) = (class_codes(&l_sig), class_codes(&r_sig));
        if nl == left && nr == right {
            return pass;
        }
        left.copy_from_slice(&nl);
        right.copy_from_slice(&nr);
    }
    panic!("template partition failed to stabilize");
}

struct Node {
    elapsed: u128,
    cpu: u128,
    after: Vec<usize>,
    scaled: bool,
}

#[derive(Default)]
struct Dag {
    nodes: Vec<Node>,
}

impl Dag {
    fn push(&mut self, elapsed: u128, cpu: u128, after: Vec<usize>, scaled: bool) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Node {
            elapsed,
            cpu,
            after,
            scaled,
        });
        id
    }

    fn then(&mut self, elapsed: u128, cpu: u128) -> usize {
        let after = self.nodes.len().checked_sub(1).into_iter().collect();
        self.push(elapsed, cpu, after, true)
    }

    fn branch(&mut self, elapsed: u128, cpu: u128, after: Vec<usize>) -> usize {
        self.push(elapsed, cpu, after, true)
    }

    fn raw(&mut self, elapsed: u128, cpu: u128) -> usize {
        let after = self.nodes.len().checked_sub(1).into_iter().collect();
        self.push(elapsed, cpu, after, false)
    }

    fn schedule(&self, count: u128) -> (u128, u128) {
        let mut ends = vec![0u128; self.nodes.len()];
        let mut cpu_ns = 0u128;
        for (i, node) in self.nodes.iter().enumerate() {
            let start = node.after.iter().map(|&p| ends[p]).max().unwrap_or(0);
            let (time, cpu) = if node.scaled {
                (node.elapsed * count, node.cpu * count)
            } else {
                (node.elapsed, node.cpu)
            };
            ends[i] = start + time;
            cpu_ns += cpu;
        }
        (ends[self.nodes.len() - 1], cpu_ns)
    }
}

fn demand(task: &Task, split: usize, sources: [u8; 2]) -> (u128, u128) {
    let mut latest = 0u8;
    let mut effective = 0u8;
    for a in task.actions {
        latest |= a.latest;
        effective |= a.effective;
        if a.insert {
            latest |= a.write.map_or(0, |k| 1u8 << k);
        }
    }
    let (mut direct, mut pull, mut total) = (0u128, 0u128, 0u128);
    for key in 0..4 {
        let side = usize::from(!LEFT[split].contains(&key));
        let n = 2 * u128::from(((latest >> key) & 1) + ((effective >> key) & 1));
        total += n;
        match sources[side] {
            0 => direct += n,
            1 => pull += n,
            _ => {}
        }
    }
    assert!(total >= 4, "task below inherited probe floor");
    (direct, pull)
}

pub fn oracle(
    task: &Task,
    code: [u8; 8],
    row: &Row,
    service: [u64; 7],
    lanes: u8,
    independent: bool,
    passes_cache: &mut BTreeMap<(&'static str, usize), u64>,
) -> Expected {
    assert!(matches!(lanes, 1 | 2));
    let seal = code[0] as usize;
    let split = code[1] as usize;
    let fields = code[2] == 1;
    let sources = [code[4], code[5]];
    let gaps = [code[6], code[7]];
    let fold = code[3] == 1;
    assert_eq!(fold, seal != 2, "non-admissible fold");
    let h = u128::from(row.h);
    let g = u128::from(row.g);
    let count = u128::from(row.count);
    let budget = u128::from(row.budget);
    let [check, write, rate, flight, vote, local, predicate] = service.map(u128::from);
    let work = |v: u128| (v, v);
    let pass = |bytes: u128| {
        let t = ceil(bytes, rate);
        (t, t)
    };
    let wire = |bytes: u128| ceil(8 * bytes, g);
    let round = (write + 2 * flight, 4 * write);
    let reads = |calls: u128, turns: u128| {
        (
            calls * 1_000 + turns * (check + 2 * flight),
            calls * 1_000 + turns * 4 * check,
        )
    };
    let (direct, pull_demand) = demand(task, split, sources);
    let validation = predicate * (8 + direct);
    let any_symbol = sources.contains(&3);
    let any_pull = sources.contains(&1);
    let any_replay = gaps.contains(&3);
    let passes = if any_symbol {
        *passes_cache
            .entry((task.name, split))
            .or_insert_with(|| template_passes(task, split))
    } else {
        0
    };

    let shadows = gaps.iter().filter(|&&gap| gap == 4).count() as u128;
    let non_replica = sources.iter().filter(|&&source| source != 0).count() as u128;
    let units = match seal {
        0 => 0,
        1 => 1,
        2 => 4,
        _ => unreachable!(),
    } + non_replica
        + shadows;
    let extra_wire = 256 * units;
    let visits = ceil(4 * extra_wire, rate);
    let bind = (wire(extra_wire) + visits, visits);

    let point = u128::from(row.reads == 11);
    let useful = if row.h == 16_384 {
        9_440u128
    } else {
        15_104u128
    };
    let late = u128::from(row.late);
    let mut g = Dag::default();
    for (e, c) in [
        reads(u128::from(row.reads - 2), u128::from(row.checks - 2)),
        work(u128::from(row.caller)),
        work(2_000),
        (round.0 + wire(31_232), round.1),
        pass(61_440),
    ] {
        g.then(e, c);
    }
    if seal == 1 {
        g.then(validation, validation);
    }
    for (e, c) in [
        (local, 2 * local),
        pass((8 + 2 * late) * (h + 4_096)),
        (u128::from(row.wire_ns), 0),
        pass(2 * h),
    ] {
        g.then(e, c);
    }
    if !fold {
        g.then(round.0, round.1);
    }
    for &gap in &gaps {
        if gap == 4 {
            let (e, c) = pass(1_024);
            g.then(e, c);
        }
    }
    if any_replay {
        for _ in 0..2 {
            let (e, c) = pass(h);
            g.then(e, c);
        }
    }
    if any_symbol {
        let compile = 2 * 324 * (1 + 3 * u128::from(passes)) * predicate;
        g.then(compile, compile);
        let (e, c) = pass(4_096);
        g.then(e, c);
    }
    for &source in &sources {
        if matches!(source, 2 | 3) {
            g.then(0, 0);
        }
    }
    g.then(0, 0);
    if any_pull {
        let extra = predicate * pull_demand;
        g.then(round.0 + extra, round.1 + extra);
    }
    for &source in &sources {
        if !matches!(source, 2 | 3) {
            g.then(0, 0);
        }
    }
    g.then(bind.0, bind.1);
    let bound = g.then(round.0, round.1);
    let a = g.then(validation, validation);
    let b = if lanes == 1 {
        g.then(validation, validation)
    } else {
        g.branch(validation, validation, vec![bound])
    };
    let mut join = if lanes == 1 { vec![b] } else { vec![a, b] };
    if seal == 2 {
        let (e, c) = pass(2 * h);
        g.branch(e, c, join.clone());
        g.then(round.0, round.1);
        g.then(local, 2 * local);
        join = vec![g.nodes.len() - 1];
    }
    if seal == 1 {
        let deps = if independent {
            vec![bound]
        } else {
            join.clone()
        };
        let vote_node = g.branch(vote, 0, deps);
        join.push(vote_node);
        let (e, c) = pass(2 * h);
        g.branch(e, c, join.clone());
    } else {
        g.branch(vote, 0, join.clone());
    }
    let (e, c) = pass(16_384);
    g.then(e, c);
    if !fields && seal != 2 {
        let (e, c) = pass(2 * useful);
        g.then(e, c);
    }
    for (e, c) in [(5_000, 5_000), round, (0, 0), reads(2, 2)] {
        g.then(e, c);
    }
    if fields {
        let (e, c) = pass(h + point * 1_024 + 3 * 1_536);
        g.then(e, c);
    }
    let deliver = pass(3 * ((1 + point * 8) * 1_024 + h + point * 2_048));
    for (e, c) in [deliver, pass(2 * h), pass(163_840), (1_500, 3_000)] {
        g.then(e, c);
    }
    let seals = count.div_ceil(3) * local;
    g.raw(seals, 2 * seals);
    let support = ceil(SUPPORT_BYTES, rate);
    g.raw(0, ceil(support * budget, 800_000_000));
    let (elapsed, cpu) = g.schedule(count);
    Expected {
        elapsed_ns: u64::try_from(elapsed).unwrap(),
        cpu_ns: u64::try_from(cpu).unwrap(),
        extra_wire: u64::try_from(extra_wire).unwrap(),
        hot_bytes: u64::try_from(extra_wire).unwrap(),
        template_passes: passes,
    }
}
