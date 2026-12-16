//! The bounded generated plan and the witness it must leave behind.
use super::records::{self, Branched, Commit, Corpus, Event, FeedTx, TOKENS};
use crate::bench_frames::pool::code::packing::history::History;
use crate::bench_server::protocol::{BranchCut, StoreId};
use crate::bench_server::report::LatencyRow;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Everything `verify` needs to rebuild the same oracle after a cold rebind.
#[derive(Serialize, Deserialize)]
pub(super) struct Witness {
    pub seed: Seed,
    pub growth: Growth,
    pub writer: LatencyRow,
    pub reader: Reader,
    pub conflict: Value,
    pub guard: Value,
    pub replay: Replay,
    pub range: Page,
    pub search: Ranked,
    pub fork: Fork,
    pub branch: Branch,
    pub stream: Stream,
    pub outcomes: Outcomes,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Seed {
    pub store: StoreId,
    pub head: u64,
    pub events: u64,
    pub sealed: u64,
    pub keys: usize,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Growth {
    pub before: u64,
    pub after: u64,
    pub commits: u64,
    pub events: u64,
    pub plan: Vec<Commit>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Reader {
    pub points: u64,
    pub overlaps: u64,
    pub latency: LatencyRow,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Replay {
    pub request_id: String,
    pub sequence: u64,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Page {
    pub prefix: String,
    pub pages: u64,
    pub rows: u64,
    pub rank: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Ranked {
    pub text: String,
    pub terms: Vec<String>,
    pub documents: u64,
    pub tokens: u64,
    pub hits: u64,
    pub rank: Vec<String>,
    pub path: String,
    pub latency: LatencyRow,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Fork {
    pub name: String,
    pub id: StoreId,
    pub base: BranchCut,
    pub sequence: u64,
    pub commit: Commit,
    pub outcome: Value,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Branch {
    pub point: Value,
    pub absent_on_main: bool,
    pub range: Page,
    pub search: Ranked,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Stream {
    pub name: String,
    pub started: u64,
    pub pages: u64,
    pub pending: Pending,
    pub acknowledged: u64,
    pub lag: u64,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Pending {
    pub after: u64,
    pub through: u64,
    pub head: u64,
    pub token: String,
    pub requests: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Outcomes {
    pub committed: u64,
    pub conflict: u64,
    pub duplicate: u64,
}

/// The bounded generated commits of one mixed exercise.
pub(super) struct Plan {
    pub main: Vec<Commit>,
    pub fork: Commit,
}

pub(super) fn build(n: u64, target: &str) -> Plan {
    let record = |kind: &str, sequence: u64, request_id: &str, entities: &[(&str, usize)]| Commit {
        kind: kind.into(),
        sequence,
        request_id: request_id.into(),
        events: entities
            .iter()
            .map(|(entity, token)| Event {
                entity: (*entity).into(),
                token: TOKENS[*token].into(),
            })
            .collect(),
    };
    Plan {
        main: vec![
            record("autonomous", n + 1, "mixed/one", &[("/mixed/one", 0)]),
            record("revision", n + 2, "mixed/revision", &[(target, 1)]),
            record(
                "atomic",
                n + 3,
                "mixed/pair",
                &[("/mixed/pair/a", 0), ("/mixed/pair/b", 0)],
            ),
            record("guarded", n + 4, "mixed/guarded", &[("/mixed/guarded", 1)]),
        ],
        fork: record("branch", n + 5, "mixed/branch", &[("/mixed/branch", 2)]),
    }
}

/// Apply the generated commits in order; the result is the answer control.
pub(super) fn replay(seeded: &Corpus, plan: &Plan) -> (Corpus, Vec<Vec<Branched>>) {
    let mut corpus = seeded.clone();
    let applied = plan
        .main
        .iter()
        .map(|commit| corpus.apply(commit, ("main", seeded.store)))
        .collect();
    (corpus, applied)
}

pub(super) fn main_feed(
    store: StoreId,
    h: &History,
    plan: &Plan,
    applied: &[Vec<Branched>],
    index: usize,
) -> FeedTx {
    let n = h.writes.len();
    if index < n {
        FeedTx::original(store, h.keys, &h.writes, index)
    } else {
        FeedTx::mixed(store, &plan.main[index - n], applied[index - n].clone())
    }
}

pub(super) fn grown_payload(plan: &Plan) -> u64 {
    plan.main
        .iter()
        .flat_map(|commit| commit.events.iter().map(move |event| (commit, event)))
        .map(|(commit, event)| {
            records::body(&commit.kind, &event.entity, commit.sequence, &event.token).len() as u64
        })
        .sum()
}
