use qoredb_goals::convergence::causal::portfolio::inventory;
use serde_json::Value;

pub(super) const SERVICE: [u64; 7] = [500, 500, 32, 500, 16_000, 1_000, 100];

const SUPPORT_BYTES: u128 = 2_469_986_304 + 82_332_877 + 117_618_396 + 2 * 835_584_000;
pub(super) const HOT_CAP: i128 = 65_536;
const VOTER_EXTENTS: i128 = 61_440;
const SHADOW_BYTES: i128 = 1_024;

fn ceil(a: i128, b: i128) -> i128 {
    assert!(a >= 0 && b > 0);
    if a == 0 { 0 } else { (a - 1) / b + 1 }
}

fn pass(bytes: i128) -> (i128, i128) {
    let time = ceil(bytes, 32);
    (time, time)
}

fn wire(bytes: i128, g: i128) -> i128 {
    ceil(8 * bytes, g)
}

fn reads(calls: i128, turns: i128) -> (i128, i128) {
    (calls * 1_000 + turns * 1_500, calls * 1_000 + turns * 2_000)
}

struct Node {
    elapsed: i128,
    cpu: i128,
    after: Vec<usize>,
    scaled: bool,
}

#[derive(Default)]
struct Dag {
    nodes: Vec<Node>,
}

impl Dag {
    fn push(&mut self, elapsed: i128, cpu: i128, after: Vec<usize>, scaled: bool) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Node {
            elapsed,
            cpu,
            after,
            scaled,
        });
        id
    }
    fn then(&mut self, elapsed: i128, cpu: i128) -> usize {
        let after = self.nodes.len().checked_sub(1).into_iter().collect();
        self.push(elapsed, cpu, after, true)
    }
    fn branch(&mut self, elapsed: i128, cpu: i128, after: Vec<usize>) -> usize {
        self.push(elapsed, cpu, after, true)
    }
    fn raw(&mut self, elapsed: i128, cpu: i128) -> usize {
        let after = self.nodes.len().checked_sub(1).into_iter().collect();
        self.push(elapsed, cpu, after, false)
    }
    fn schedule(&self, count: i128) -> (i128, i128) {
        let mut ends = vec![0i128; self.nodes.len()];
        let mut cpu = 0i128;
        for (i, node) in self.nodes.iter().enumerate() {
            let start = node.after.iter().map(|&p| ends[p]).max().unwrap_or(0);
            let (elapsed, cpu_node) = if node.scaled {
                (node.elapsed * count, node.cpu * count)
            } else {
                (node.elapsed, node.cpu)
            };
            ends[i] = start + elapsed;
            cpu += cpu_node;
        }
        (ends[self.nodes.len() - 1], cpu)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Mix {
    pub(super) useful: i128,
    pub(super) body: i128,
    pub(super) payload: i128,
    pub(super) stage: i128,
    pub(super) residual: i128,
    pub(super) vote_body: i128,
    pub(super) staged: bool,
}

pub(super) fn route_mix(route: usize, h: u64) -> Mix {
    let useful = if h == 16_384 { 9_440 } else { 15_104 };
    let body = i128::from(h) + 4_096;
    let payload = match route {
        0 => 0,
        1 | 2 => 2 * useful,
        3 | 4 | 5 | 7 => useful / 2,
        6 => useful,
        _ => panic!("unknown route"),
    };
    let staged = payload > 0;
    let stage = if staged { payload + 256 } else { 0 };
    let residual = match route {
        0 => useful,
        1 => 1,
        2 => useful,
        3 => 0,
        4 => useful / 2,
        5 => useful,
        6 => 0,
        7 => useful,
        _ => panic!("unknown route"),
    };
    let vote_body = body - useful + residual + if staged { 256 } else { 0 };
    Mix {
        useful,
        body,
        payload,
        stage,
        residual,
        vote_body,
        staged,
    }
}

pub(super) fn row_clock(row: &inventory::Row, route: usize, seal: u8) -> (i128, i128) {
    let h = i128::from(row.h);
    let g = i128::from(row.g);
    let count = i128::from(row.count);
    let budget = i128::from(row.budget);
    let late = i128::from(row.late);
    let mix = route_mix(route, row.h);
    let round = (1_500i128, 2_000i128);
    let validation = 800i128;
    let evidence = SHADOW_BYTES + if seal == 1 { 256 } else { 0 };
    let visits = ceil(4 * evidence, 32);
    let bind = (wire(evidence, g) + visits, visits);
    let point = if row.reads == 11 { 1i128 } else { 0 };
    let mut dag = Dag::default();
    for (elapsed, cpu) in [
        reads(i128::from(row.reads - 2), i128::from(row.checks - 2)),
        (i128::from(row.caller), i128::from(row.caller)),
        (2_000, 2_000),
        (round.0 + wire(31_232, g), round.1),
        pass(61_440),
    ] {
        dag.then(elapsed, cpu);
    }
    if seal == 1 {
        dag.then(validation, validation);
    }
    dag.then(1_000, 2_000);
    let (e, c) = pass((8 + 2 * late) * mix.vote_body);
    dag.then(e, c);
    if mix.staged {
        let (e, c) = pass((8 + 2 * late) * mix.stage);
        dag.then(e, c);
        dag.then(1_500, 2_000);
        dag.then(16_000, 0);
        let debit = 6 * mix.payload
            + if mix.residual < mix.useful {
                2 * mix.useful
            } else {
                0
            };
        let (e, c) = pass(debit);
        dag.then(e, c);
    }
    let base_wire = ceil(16 * (104 + mix.body), g);
    let actual_wire = ceil(16 * (104 + mix.vote_body), g)
        + if mix.staged {
            ceil(16 * mix.stage, g)
        } else {
            0
        };
    let wire_ns = i128::from(row.wire_ns) - base_wire + actual_wire;
    assert!(wire_ns >= 0);
    dag.then(wire_ns, 0);
    for (e, c) in [pass(2 * h), pass(1_024), pass(1_024)] {
        dag.then(e, c);
    }
    for _ in 0..2 {
        dag.then(0, 0);
    }
    dag.then(bind.0, bind.1);
    let bound = dag.then(round.0, round.1);
    let a = dag.then(validation, validation);
    let b = dag.branch(validation, validation, vec![bound]);
    let mut join = vec![a, b];
    if seal == 1 {
        let vote = dag.branch(16_000, 0, vec![bound]);
        join.push(vote);
        let (e, c) = pass(2 * h);
        dag.branch(e, c, join.clone());
    } else {
        dag.branch(16_000, 0, join);
    }
    for (e, c) in [
        pass(16_384),
        pass(2 * mix.useful),
        (5_000, 5_000),
        round,
        (0, 0),
        reads(2, 2),
    ] {
        dag.then(e, c);
    }
    let (e, c) = pass(3 * ((1 + point * 8) * 1_024 + h + point * 2_048));
    for (elapsed, cpu) in [(e, c), pass(2 * h), pass(163_840), (1_500, 3_000)] {
        dag.then(elapsed, cpu);
    }
    let seals = ceil(count, 3) * 1_000;
    dag.raw(seals, 2 * seals);
    let support = ceil(SUPPORT_BYTES as i128, 32);
    dag.raw(0, ceil(support * budget, 800_000_000));
    dag.schedule(count)
}

#[derive(Clone, Debug)]
pub(super) struct ExpectedCeiling {
    pub(super) seal: u64,
    pub(super) extra_wire: u64,
    pub(super) hot_bytes: u64,
    pub(super) limit_ns: i128,
    pub(super) reply_ns: i128,
    pub(super) margin_ns: i128,
    pub(super) fits: bool,
    pub(super) cold: Value,
}

#[derive(Clone, Debug)]
pub(super) struct ExpectedRoute {
    pub(super) stage_max_bytes: u64,
    pub(super) hot_bytes: u64,
    pub(super) extra_wire: u64,
    pub(super) cold: Value,
    pub(super) ceilings: [ExpectedCeiling; 2],
}

pub(super) fn g100_rows(rows: &[inventory::Row]) -> impl Iterator<Item = &inventory::Row> {
    rows.iter().filter(|row| row.g == 100)
}

pub(super) fn cold_fits(calendars: &Value) -> bool {
    let links = calendars["links"].as_array().unwrap();
    assert_eq!(links.len(), 2);
    assert_eq!(links[0]["g"].as_u64(), Some(50));
    assert_eq!(links[1]["g"].as_u64(), Some(100));
    assert_eq!(links[0]["fits"].as_bool(), Some(false));
    links[1]["fits"].as_bool().unwrap()
}

fn expected_route(rows: &[inventory::Row], priced: &[u8], route: usize) -> ExpectedRoute {
    let mut max_stage = 0i128;
    let mut peak_extra = 0i128;
    for row in rows {
        let mix = route_mix(route, row.h);
        max_stage = max_stage.max(mix.stage);
        let delta = 2 * (mix.vote_body + mix.stage - mix.body);
        peak_extra = peak_extra.max(delta);
    }
    let peak_extra = peak_extra.max(0);
    let staged = max_stage > 0;
    let extra_wire = SHADOW_BYTES + peak_extra;
    let hot_bytes = VOTER_EXTENTS + SHADOW_BYTES + max_stage + if staged { 256 } else { 0 };
    let cold = inventory::calendars(priced, u64::try_from(extra_wire).unwrap()).unwrap();
    let nominal = 16_000 * (1 + i128::from(staged));
    let mut ceilings = Vec::with_capacity(2);
    for seal in 0u8..=1 {
        let ceiling_extra = extra_wire + if seal == 1 { 256 } else { 0 };
        let ceiling_hot = hot_bytes + if seal == 1 { 256 } else { 0 };
        let ceiling_cold =
            inventory::calendars(priced, u64::try_from(ceiling_extra).unwrap()).unwrap();
        let (mut limit, mut reply) = (i128::MAX, i128::MAX);
        let mut cpu_ok = true;
        for row in g100_rows(rows) {
            let (elapsed, cpu) = row_clock(row, route, seal);
            let count = i128::from(row.count);
            let budget = i128::from(row.budget);
            let allowance = (budget - elapsed).div_euclid(count) + nominal;
            limit = limit.min(allowance);
            if matches!(row.label.as_str(), "Reply:1" | "Reply:2") {
                reply = reply.min(allowance);
            }
            if cpu > 4 * budget {
                cpu_ok = false;
            }
        }
        assert!(reply != i128::MAX, "missing Reply rows");
        let margin = limit - nominal;
        let fits = margin >= 0 && cpu_ok && ceiling_hot <= HOT_CAP && cold_fits(&ceiling_cold);
        ceilings.push(ExpectedCeiling {
            seal: u64::from(seal),
            extra_wire: u64::try_from(ceiling_extra).unwrap(),
            hot_bytes: u64::try_from(ceiling_hot).unwrap(),
            limit_ns: limit,
            reply_ns: reply,
            margin_ns: margin,
            fits,
            cold: ceiling_cold,
        });
    }
    ExpectedRoute {
        stage_max_bytes: u64::try_from(max_stage).unwrap(),
        hot_bytes: u64::try_from(hot_bytes).unwrap(),
        extra_wire: u64::try_from(extra_wire).unwrap(),
        cold,
        ceilings: [ceilings[0].clone(), ceilings[1].clone()],
    }
}

pub(super) fn expected_prices(rows: &[inventory::Row], priced: &[u8]) -> Vec<ExpectedRoute> {
    (0..8).map(|i| expected_route(rows, priced, i)).collect()
}
