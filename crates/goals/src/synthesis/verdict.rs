//! A bounded, private validation model. A mask is never a certificate or an ACK.
use crate::GoalError;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

mod controls;
pub use controls::{Comparison, Control, compare};

const TABLE_LIMIT: usize = 64;
type Result<T> = std::result::Result<T, GoalError>;

/// The check fails at the starting head or upon any indicated earlier commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clause {
    pub prior: u64,
    pub failed: bool,
}

/// Closed observations and implicit write checks, in their original order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub reads: Vec<Clause>,
    pub writes: Vec<Clause>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Conflict {
    Condition(usize),
    Write(usize),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Decision {
    pub checked_through: u64,
    pub sequence: Option<u64>,
    pub conflict: Option<Conflict>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct Work {
    pub source_visits: usize,
    pub union_attempts: usize,
    pub max_sources: usize,
    /// Includes the first over-budget signature, never stored as a table row.
    pub max_signatures: usize,
    pub rows: usize,
    pub evaluations: usize,
    pub lookups: usize,
    pub logical_table_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    pub decisions: Vec<Decision>,
    /// Includes successful read-only slots, which advance no feed position.
    pub accepted: u64,
    pub edges: u32,
    pub fallback: bool,
    pub work: Work,
}

struct Graph {
    parents: Vec<u64>,
    invalidates: Vec<u64>,
    denied: u64,
    writers: u64,
}

fn invalid(message: &str) -> GoalError {
    GoalError::Invalid(message.into())
}

fn below(end: usize) -> u64 {
    if end == 64 {
        u64::MAX
    } else {
        (1u64 << end) - 1
    }
}

fn slots(mut mask: u64) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let i = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        Some(i)
    })
}

impl Graph {
    fn new(requests: &[Request]) -> Result<Self> {
        let n = requests.len();
        if !(1..=64).contains(&n) {
            return Err(invalid("verdict window must have 1..=64 slots"));
        }
        let mut g = Self {
            parents: vec![0; n],
            invalidates: vec![0; n],
            denied: 0,
            writers: 0,
        };
        for (i, r) in requests.iter().enumerate() {
            if (r.reads.is_empty() && r.writes.is_empty())
                || r.reads.len() > 256
                || r.writes.len() > 256
            {
                return Err(invalid("invalid guard or mutation count"));
            }
            for guard in r.reads.iter().chain(&r.writes) {
                if guard.prior & !g.writers != 0 {
                    return Err(invalid(
                        "a guard references a non-preceding writer or read-only request",
                    ));
                }
                g.parents[i] |= guard.prior;
                if guard.failed {
                    g.denied |= 1 << i;
                }
            }
            for j in slots(g.parents[i]) {
                g.invalidates[j] |= 1 << i;
            }
            if !r.writes.is_empty() {
                g.writers |= 1 << i;
            }
        }
        Ok(g)
    }

    /// Direct ordered adjudication. Also the exact escape on excess width.
    fn ordered(&self, start: usize, end: usize, incoming: u64) -> Effect {
        let mut row = Effect::default();
        for i in start..end {
            if (incoming | self.denied | row.blocks) & (1 << i) == 0 {
                row.accepted |= 1 << i;
                row.blocks |= self.invalidates[i];
            }
        }
        row
    }

    fn explain(&self, requests: &[Request], head: u64, accepted: u64) -> Result<Vec<Decision>> {
        let committed = accepted & self.writers;
        head.checked_add(u64::from(committed.count_ones()))
            .ok_or_else(|| invalid("feed position exhausted"))?;
        let mut decisions = Vec::with_capacity(requests.len());
        for (i, r) in requests.iter().enumerate() {
            let earlier = committed & below(i);
            let fails = |c: &Clause| c.failed || (c.prior & earlier) != 0;
            let conflict = r
                .reads
                .iter()
                .position(fails)
                .map(Conflict::Condition)
                .or_else(|| r.writes.iter().position(fails).map(Conflict::Write));
            if conflict.is_none() != (accepted & (1 << i) != 0) {
                return Err(invalid("winning mask disagrees with original observations"));
            }
            let checked_through = head + u64::from(earlier.count_ones());
            let sequence = (committed & (1 << i) != 0).then(|| checked_through + 1);
            decisions.push(Decision {
                checked_through,
                sequence,
                conflict,
            });
        }
        Ok(decisions)
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct Effect {
    accepted: u64,
    blocks: u64,
}

struct Table {
    inside: u64,
    rows: BTreeMap<u64, Effect>,
}

impl Table {
    fn lookup(&self, blocked: u64, work: &mut Work) -> Result<Effect> {
        work.lookups += 1;
        self.rows
            .get(&(blocked & self.inside))
            .copied()
            .ok_or_else(|| invalid("missing interval signature"))
    }
}

// States are *effects on this interval*, not assignments of the outside
// world. Consider even impossible combinations, without enumerating subsets.
fn signatures(g: &Graph, start: usize, inside: u64, work: &mut Work) -> Option<BTreeSet<u64>> {
    let mut sources = 0;
    let mut keys = BTreeSet::from([0]);
    work.max_signatures = work.max_signatures.max(1);
    for &mask in &g.invalidates[..start] {
        work.source_visits += 1;
        let effect = mask & inside;
        if effect == 0 {
            continue;
        }
        sources += 1;
        work.max_sources = work.max_sources.max(sources);
        let prior: Vec<_> = keys.iter().copied().collect();
        for key in prior {
            work.union_attempts += 1;
            if keys.insert(key | effect) {
                work.max_signatures = work.max_signatures.max(keys.len());
                if keys.len() > TABLE_LIMIT {
                    return None;
                }
            }
        }
    }
    Some(keys)
}

// None is reserved for a resource fallback. Missing child rows and invalid
// observations must not be hidden by running the ordinary algorithm instead.
fn table(
    g: &Graph,
    start: usize,
    end: usize,
    split: bool,
    work: &mut Work,
) -> Result<Option<Table>> {
    let inside = below(end) ^ below(start);
    let Some(keys) = signatures(g, start, inside, work) else {
        return Ok(None);
    };
    let children = if split && end - start > 1 {
        let mid = start + (end - start) / 2;
        let Some(left) = table(g, start, mid, true, work)? else {
            return Ok(None);
        };
        let Some(right) = table(g, mid, end, true, work)? else {
            return Ok(None);
        };
        Some((left, right))
    } else {
        None
    };
    let mut rows = BTreeMap::new();
    for incoming in keys {
        let effect = if let Some((left, right)) = &children {
            let a = left.lookup(incoming, work)?;
            let b = right.lookup(incoming | a.blocks, work)?;
            work.evaluations += 1;
            Effect {
                accepted: a.accepted | b.accepted,
                blocks: a.blocks | b.blocks,
            }
        } else {
            work.evaluations += end - start;
            g.ordered(start, end, incoming)
        };
        rows.insert(incoming, effect);
        work.rows += 1;
        // Logical u64 key and two u64 masks. Not allocator footprint.
        work.logical_table_bytes += 24;
    }
    Ok(Some(Table { inside, rows }))
}

fn evaluate(g: &Graph, requests: &[Request], head: u64) -> Result<Report> {
    let mut work = Work::default();
    let n = requests.len();
    let root = table(g, 0, n, true, &mut work)?;
    let fallback = root.is_none();
    let accepted = match root {
        Some(root) => root.lookup(0, &mut work)?.accepted,
        None => {
            work.evaluations += n;
            g.ordered(0, n, 0).accepted
        }
    };
    let decisions = g.explain(requests, head, accepted)?;
    Ok(Report {
        decisions,
        accepted,
        fallback,
        edges: g.parents.iter().map(|p| p.count_ones()).sum(),
        work,
    })
}

/// The caller supplies complete guard evidence for a frozen order at one
/// parent. There is deliberately no publication operation on this result.
pub fn solve(requests: &[Request], head: u64) -> Result<Report> {
    evaluate(&Graph::new(requests)?, requests, head)
}

/// No counterfactual tables or guesses. Always pays one ordered pass.
pub fn ordered(requests: &[Request], head: u64) -> Result<Vec<Decision>> {
    let g = Graph::new(requests)?;
    let winners = g.ordered(0, requests.len(), 0).accepted;
    g.explain(requests, head, winners)
}

/// Check an untrusted proposal against the supplied, complete facts. A match
/// determines the same decisions, not the identity or freshness of those facts.
pub fn check_proposal(
    requests: &[Request],
    head: u64,
    guess: u64,
) -> Result<Option<Vec<Decision>>> {
    let g = Graph::new(requests)?;
    if guess & !below(requests.len()) != 0 {
        return Ok(None);
    }
    // Each check reads only the proposal, never a sibling check's result.
    let consistent = requests.iter().enumerate().all(|(i, r)| {
        let blocked = r
            .reads
            .iter()
            .chain(&r.writes)
            .any(|c| c.failed || c.prior & guess != 0);
        blocked == (guess & (1 << i) == 0)
    });
    if !consistent {
        return Ok(None);
    }
    g.explain(requests, head, guess).map(Some)
}
