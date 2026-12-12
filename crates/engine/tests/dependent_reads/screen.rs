use serde::Serialize;

use super::policy::{self, FIXED, Memory, Rule, Signals};
use super::protocol::{
    self, Barrier, Intent, Journal, Launch, Path, Plan, Scope, Side, Snapshot, Traffic,
};

const N: u32 = 32;
const PERIOD: u32 = 24;
const FIXED_TICKS: u32 = 12;
const PROFILES: [&str; 8] = [
    "declared",
    "predictable",
    "ambiguous",
    "changing",
    "spaced",
    "burst",
    "mixed",
    "private",
];

struct Event {
    signals: Signals,
    intent: Intent,
    snapshot: Snapshot,
}

fn event(profile: &str, i: u32, path: Path, memory: Memory) -> Event {
    let cue = Side::Left.flip(i / 4 % 2 == 1);
    let residual = match profile {
        "declared" => false,
        "predictable" => i.is_multiple_of(2),
        "ambiguous" | "private" => matches!(i % 4, 1 | 2),
        "changing" => i / 8 % 2 == 1,
        "spaced" => i % 8 == 7,
        "burst" => (12..16).contains(&i),
        "mixed" => cue == Side::Right && matches!(i % 4, 1 | 2),
        _ => unreachable!(),
    };
    let target = cue.flip(residual);
    let scope = Scope {
        domain: 1,
        branch: u8::from(profile == "private"),
        policy: 1,
        cut: u64::from(i) + 1,
    };
    Event {
        signals: Signals {
            cue,
            previous: memory.prior(scope),
            declared: (profile == "declared").then_some(target),
            slots: if scope.permits_advance() {
                path.width
            } else {
                0
            },
        },
        intent: Intent {
            id: u64::from(i),
            scope,
            amount: 7,
        },
        snapshot: Snapshot::new(scope, target),
    }
}

#[derive(Clone, Debug, Serialize, Default)]
struct Score {
    name: String,
    acked: u32,
    hops: u32,
    bytes: u32,
    misses: u32,
    longest: u32,
    work: u32,
    peak_wait: u32,
    peak: u32,
    debt: u32,
    pass: bool,
}

fn simulate(profile: &str, path: Path, price: u32, rule: Option<Rule>, overhead: u32) -> Score {
    let mut score = Score {
        name: rule.map_or_else(|| "Oracle".to_owned(), Rule::name),
        ..Score::default()
    };
    let mut journal = Journal::default();
    let mut memory = Memory::default();
    let mut run = 0;
    let mut finish = 0;
    for i in 0..N {
        let e = event(profile, i, path, memory);
        let plan = match rule {
            Some(controller) => controller.plan(e.signals),
            None => Plan {
                launch: if e.signals.slots > 0 {
                    Launch::One(e.snapshot.target)
                } else {
                    Launch::Wait
                },
                forward: true,
            },
        };
        let mut traffic = Traffic::default();
        let read = protocol::fetch(e.intent, plan, path, e.snapshot, &mut traffic).unwrap();
        let receipt = journal
            .finish(read, e.snapshot, &mut traffic, Barrier::Ack)
            .unwrap();
        assert!(traffic.validated && traffic.bytes() <= 384);
        assert_eq!(receipt.selected, e.snapshot.target);
        assert_eq!(receipt.position, i as usize + 1);
        assert_eq!(journal.effects(receipt), [-7, 7]);
        assert_eq!(journal.retry(e.intent), Ok(Some(receipt)));
        memory.observe(e.intent.scope, e.signals.cue, receipt);

        score.acked += 1;
        score.hops += traffic.hops;
        score.bytes += traffic.bytes();
        score.misses += u32::from(traffic.missed);
        run = if traffic.missed { run + 1 } else { 0 };
        score.longest = score.longest.max(run);
        let extra = (traffic.bytes() - 256) / 128;
        let work = FIXED_TICKS + 4 * traffic.hops + extra * price + overhead;
        score.work += work;
        let due = PERIOD * i;
        let start = due.max(finish);
        score.peak_wait = score.peak_wait.max(start - due);
        finish = start + work;
        score.peak = score.peak.max(finish - due);
    }
    score.debt = finish.saturating_sub(PERIOD * N);
    score.pass = score.acked == N && score.work * 10 <= 9 * N * PERIOD && score.peak <= 32;
    score
}

// Independent work bound: count destinations per permitted information cell.
fn cell_bound(profile: &str, path: Path, price: u32) -> u32 {
    let mut counts = [[0u32; 2]; 4];
    let mut previous = false;
    for i in 0..N {
        let e = event(profile, i, path, Memory::default());
        let target = e.snapshot.target;
        let cell = (e.signals.cue as usize) * 2 + usize::from(previous);
        counts[cell][target as usize] += 1;
        previous = e.signals.cue != target;
    }
    if profile == "ambiguous" || profile == "private" {
        assert_eq!(counts, [[4, 4]; 4]);
    }
    let mut total = 0;
    for [left, right] in counts {
        let n = left + right;
        let shortcut = 4 * u32::from(!path.near);
        let mut penalty = n * shortcut;
        if profile != "private" {
            penalty = penalty.min(left.min(right) * (shortcut + price));
            if path.width == 2 {
                penalty = penalty.min(n * price);
            }
        }
        total += 20 * n + penalty;
    }
    total
}

fn best(scores: &[Score]) -> Option<&Score> {
    scores
        .iter()
        .filter(|s| s.pass)
        .min_by_key(|s| (s.work, s.peak))
}

fn cell(profile: &str, path: Path, price: u32) {
    let fixed = FIXED.map(|rule| simulate(profile, path, price, Some(rule), 0));
    let oracle = simulate(profile, path, price, None, 0);
    let slots = if matches!(profile, "private" | "declared") {
        0
    } else {
        path.width
    };
    let evaluate = |charge| {
        policy::tables(slots)
            .map(|table| simulate(profile, path, price, Some(table), charge))
            .collect::<Vec<_>>()
    };
    let tables = evaluate(0);
    let charged = evaluate(1);
    let minimum = tables.iter().map(|s| s.work).min().unwrap();
    assert_eq!(minimum, cell_bound(profile, path, price));
    assert!(oracle.work <= minimum);
    assert!(fixed.iter().all(|s| minimum <= s.work));
    for (plain, paid) in tables.iter().zip(&charged) {
        assert_eq!(plain.work + N, paid.work);
        assert_eq!(plain.bytes, paid.bytes);
    }
    println!(
        "dependency-cell {}",
        serde_json::json!({
            "profile":profile,
            "placement":if path.near {"near"} else {"remote"},
            "width":path.width, "price":price, "fixed":fixed, "best":best(&fixed),
            "oracle":oracle, "maps":tables.len(), "minimum":minimum,
            "table":best(&tables), "charged":best(&charged),
        })
    );
}

#[test]
fn dependent_read_screen() {
    for profile in PROFILES {
        for near in [true, false] {
            for width in [1, 2] {
                let path = Path {
                    near,
                    width,
                    directory: [1, 1],
                };
                for price in [1, 4] {
                    cell(profile, path, price);
                }
            }
        }
    }
}
