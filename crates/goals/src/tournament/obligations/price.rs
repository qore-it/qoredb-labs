use super::{
    graph::{Graph, Op},
    *,
};

const SUPPORT: u64 = 2_469_986_304 + 82_332_877 + 117_618_396 + 2 * 835_584_000;

pub(super) type Service = [u64; 7];

#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
pub(super) struct Clock {
    pub elapsed_ns: u64,
    pub cpu_ns: u64,
}

impl Clock {
    pub fn margin(self, r: &Row) -> i64 {
        (r.budget as i64 - self.elapsed_ns as i64)
            .min((4 * r.budget) as i64 - self.cpu_ns as i64)
            .div_euclid(r.count as i64)
    }
}

#[derive(Serialize)]
struct Trace {
    start: u64,
    end: u64,
    cpu: u64,
}

struct Work<'a> {
    row: &'a Row,
    service: Service,
    demand: Demand,
    extra_wire: u64,
}

impl Work<'_> {
    fn charge(&self, op: Op) -> (u64, u64) {
        use Op::*;
        let [check, write, rate, flight, vote, local, predicate] = self.service;
        let r = self.row;
        let h = r.h;
        let point = u64::from(r.reads == 11);
        let validation = predicate * (8 + self.demand.direct);
        let work = |v| (v, v);
        let pass = |bytes: u64| work(bytes.div_ceil(rate));
        let wire = |bytes: u64| (8 * bytes).div_ceil(r.g);
        let round = (write + 2 * flight, 4 * write);
        let reads = |calls: u64, turns: u64| {
            (
                calls * 1_000 + turns * (check + 2 * flight),
                calls * 1_000 + turns * 4 * check,
            )
        };
        match op {
            PriorReads => reads(r.reads - 2, r.checks - 2),
            Caller => work(r.caller),
            Setup => work(2_000),
            Transfer => (round.0 + wire(31_232), round.1),
            VerifyTransfer => pass(61_440),
            ReplayInput => work(validation),
            InstallParent | ProtectEffects => (local, 2 * local),
            Transport => pass((8 + 2 * u64::from(r.late)) * (h + 4_096)),
            Wire => (r.wire_ns, 0),
            Canonical => pass(2 * h),
            Offer | PublishTurn | CloseOwners | Learn => round,
            Fact(_, _) | SelectOrder | Acknowledge => work(0),
            Shadow(_) => pass(1_024),
            Journal { .. } => pass(h),
            Pull => {
                let extra = predicate * self.demand.pull;
                (round.0 + extra, round.1 + extra)
            }
            Compile => work(2 * 324 * (1 + 3 * self.demand.passes) * predicate),
            Template => pass(4_096),
            BindEvidence => {
                let visits = (4 * self.extra_wire).div_ceil(rate);
                (wire(self.extra_wire) + visits, visits)
            }
            Validate(_) => work(validation),
            PrepareImages | ReadBack => pass(2 * h),
            Vote(_) => (vote, 0),
            BindDirectory => pass(16_384),
            Materialize => pass(2 * if h == 16_384 { 9_440 } else { 15_104 }),
            Apply => work(5_000),
            CurrentReads => reads(2, 2),
            FieldAccess => pass(h + point * 1_024 + 3 * 1_536),
            Deliver => pass(3 * ((1 + point * 8) * 1_024 + h + point * 2_048)),
            ExactRetry => pass(2 * h),
            NativeHistory => pass(163_840),
            Observe => (1_500, 3_000),
            Terminal | Support => unreachable!("window level charge"),
        }
    }
}

impl Graph {
    fn schedule(&self, w: &Work<'_>, mut emit: impl FnMut(Trace)) -> Clock {
        let r = w.row;
        let mut ends = [0u64; 64];
        let mut cpu_ns = 0;
        for (i, node) in self.nodes.iter().enumerate() {
            let start = node
                .after
                .iter()
                .map(|&p| ends[p])
                .max()
                .unwrap_or_default();
            let (time, cpu) = match node.op {
                Op::Terminal => {
                    let seals = r.count.div_ceil(3) * w.service[5];
                    (seals, 2 * seals)
                }
                Op::Support => {
                    let support = SUPPORT.div_ceil(w.service[2]);
                    (0, (support * r.budget).div_ceil(800_000_000))
                }
                op => {
                    let (time, cpu) = w.charge(op);
                    (time * r.count, cpu * r.count)
                }
            };
            ends[i] = start + time;
            cpu_ns += cpu;
            emit(Trace {
                start,
                end: ends[i],
                cpu,
            });
        }
        Clock {
            elapsed_ns: ends[self.nodes.len() - 1],
            cpu_ns,
        }
    }

    pub fn evaluate(&self, row: &Row, service: Service, demand: Demand, extra_wire: u64) -> Clock {
        self.schedule(
            &Work {
                row,
                service,
                demand,
                extra_wire,
            },
            |_| {},
        )
    }
}

/// Explain one bounded hypothetical row. Only the pinned inventory can enter a receipt.
pub fn explain(
    task: Task,
    code: Code,
    row: &Row,
    service: Service,
    lanes: u8,
    independent: bool,
) -> Result<Value> {
    let p = parse(code)?;
    let graph = Graph::compile(p, lanes, independent)?;
    let demand = Demand::for_task(task, p)?;
    ensure(
        matches!(row.h, 16_384 | 20_480)
            && matches!(row.g, 50 | 100)
            && matches!((row.reads, row.checks), (11, 5 | 11) | (2, 2))
            && (1..=12_563).contains(&row.count)
            && (1..=800_000_000).contains(&row.budget)
            && row.wire_ns <= 1_000_000
            && row.caller <= 16_000
            && service.iter().all(|n| (1..=1_000_000).contains(n)),
        "unbounded demand or invalid service",
    )?;
    let extra_wire = graph.wire();
    let mut trace = Vec::new();
    let c = graph.schedule(
        &Work {
            row,
            service,
            demand,
            extra_wire,
        },
        |item| trace.push(item),
    );
    Ok(
        json!({"code":code,"task":task.name,"row":row,"service":service,"demand":demand,
        "lanes":lanes,"independent_vote":independent,"graph":graph,"trace":trace,
        "elapsed_ns":c.elapsed_ns,"cpu_ns":c.cpu_ns,"extra_wire":extra_wire,
        "hot_bytes":extra_wire,"template_passes":demand.passes,"margin_ns":c.margin(row)}),
    )
}
