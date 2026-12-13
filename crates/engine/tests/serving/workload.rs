//! Serving 013: one physical close, individually pinned outcomes.

#[path = "workload/finish.rs"]
mod finish;
#[path = "workload/inspect.rs"]
mod inspect;
#[path = "workload/model.rs"]
mod model;
#[path = "workload/timed.rs"]
mod timed;

use crate::oracle::Oracle;
use model::{Group, at, text, view, write};
use qoredb::handoff::branches::{Action, Rule, Select, View};
use qoredb::quorum::{Batch, Failure, Leader, Mode, Network, Verdict};
use serde::Serialize;
use std::time::Instant;

pub use inspect::Checks;

/// Deterministic keys of timed group `ordinal`. `target` is `low` when hot and
/// `other` when spread; the ranges never alias the example or the erased key.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Keys {
    pub low: u8,
    pub high: u8,
    pub other: u8,
    pub unaffected: u8,
    pub target: u8,
}

impl Keys {
    pub fn new(ordinal: u64, hot: bool) -> Self {
        assert!(ordinal < 16, "ordinal must be 0..=15");
        let ordinal = ordinal as u8;
        let low = 8 + ordinal;
        let other = 24 + ordinal;
        Self {
            low,
            high: 130 + ordinal,
            other,
            unaffected: 90 + ordinal,
            target: if hot { low } else { other },
        }
    }
}

/// One measured group. Only `certify` is timed; `start` and `ack` are excluded
/// from the serialized evidence because they are process-local instants.
#[derive(Debug, Serialize)]
pub struct Step {
    #[serde(skip)]
    pub start: Instant,
    #[serde(skip)]
    pub ack: Instant,
    pub batch: Batch,
    pub points: u64,
    pub views: u64,
    pub ordinal: u64,
    pub hot: bool,
    pub mode: Mode,
    pub base: u64,
    pub first: u64,
    pub through: u64,
    pub ids: [u64; 4],
    pub keys: Keys,
}

impl Step {
    /// Microseconds spent inside `Leader::certify`.
    pub fn elapsed_us(&self) -> u64 {
        self.ack
            .duration_since(self.start)
            .as_micros()
            .try_into()
            .unwrap()
    }
}

/// Seed history, the example group, timed groups and the pin bookkeeping.
pub struct Workload {
    model: Oracle,
    seed_slot: u64,
    first_cut: u64,
    cuts: Vec<u64>,
    groups: Vec<Group>,
    fork_cut: Option<u64>,
    fork_cuts: Vec<u64>,
    raw: Option<View>,
    policy: u64,
    retried: u64,
    refusals: Vec<Failure>,
}

impl Workload {
    fn empty() -> Self {
        Self {
            model: Oracle::new(),
            seed_slot: 0,
            first_cut: 0,
            cuts: Vec::new(),
            groups: Vec::new(),
            fork_cut: None,
            fork_cuts: Vec::new(),
            raw: None,
            policy: 0,
            retried: 0,
            refusals: Vec::new(),
        }
    }

    /// Ordered groups closed so far: the example group, every timed group and,
    /// once `finish` has extended it, the single sibling group.
    pub fn groups(&self) -> u64 {
        self.groups.len() as u64
    }

    /// Refusals the workload established itself (changed retry, stale pins).
    pub fn refusals(&self) -> &[Failure] {
        &self.refusals
    }

    /// Groups replayed by exact retry inside `finish`, before the sibling
    /// extension; equal to `groups()` at that moment.
    pub fn retried(&self) -> u64 {
        self.retried
    }

    /// `cold` earlier ordinary commits, then one parent seed write.
    ///
    /// Request ids `1..=cold` write key 200 `cold`; id 51 is the parent seed
    /// write. The example group therefore starts at global position `cold + 2`.
    pub fn seed<N: Network>(l: &mut Leader<N>, cold: u64) -> Self {
        assert!(cold < 50, "cold prefix must not reach request id 51");
        let mut workload = Self::empty();
        for offset in 0..cold {
            let base = view(l, 0);
            workload.commit(
                l,
                1 + offset,
                0,
                &base,
                Action::Update(vec![write(200, 1, "cold")]),
            );
        }
        assert_eq!(l.head().slot, cold, "cold prefix length");
        workload.seed_slot = cold + 1;
        workload.first_cut = cold + 2;
        let base = view(l, 0);
        assert_eq!(base.cut.through, cold);
        let writes = vec![
            write(1, 1, "original"),
            write(2, 1, "two red"),
            write(3, 2, "three red"),
            write(4, 3, "four"),
            write(5, 4, "five"),
            write(6, 10, "six"),
            write(7, 1, "secret"),
        ];
        assert_eq!(
            workload.commit(l, 51, 0, &base, Action::Update(writes)),
            workload.seed_slot,
            "parent seed write position"
        );
        workload.policy = l.head().policy;
        workload.synced(l);
        workload
    }

    /// One ordered group of exactly four decisions at relative `+2 ..= +5`.
    ///
    /// `t1` blind-writes key 1 `red` at time 30 and key 129 `joint`; `t2` reads
    /// the parent value of key 1 and then writes key 2, so it conflicts; `t3`
    /// writes key 1 `blue` at time 30; `t4` writes key 1 `red` at the older
    /// time 5. All four keep their positions, including the abort, so the
    /// intermediate cuts are `+2` (`red`), `+3` (abort), `+4` (`blue`) and
    /// `+5` (late `red`).
    pub fn example<N: Network>(&mut self, l: &mut Leader<N>) -> Batch {
        assert_eq!(
            l.head().slot,
            self.seed_slot,
            "example starts at relative +2"
        );
        let base = view(l, 0);
        assert_eq!(base.cut.through, self.seed_slot);
        let mut t1 = l.begin(0, 0, 101).expect("t1 begins");
        t1.put(1, 30, "red").expect("t1 key 1");
        t1.put(129, 30, "joint").expect("t1 key 129");
        let mut t2 = l.begin(0, 0, 102).expect("t2 begins");
        let read = l.point(&mut t2, 1, Select::Latest).expect("t2 reads key 1");
        assert_eq!(read.view, base);
        assert_eq!(read.document, self.model.point(&base, 1, Select::Latest));
        assert_eq!(
            text(read.document),
            "original",
            "t2 observes the parent value"
        );
        t2.put(2, 20, "aborted").expect("t2 key 2");
        let mut t3 = l.begin(0, 0, 103).expect("t3 begins");
        t3.put(1, 30, "blue").expect("t3 key 1");
        let mut t4 = l.begin(0, 0, 104).expect("t4 begins");
        t4.put(1, 5, "red").expect("t4 key 1");
        let requests = vec![t1, t2, t3, t4];
        let writes = vec![
            vec![write(1, 30, "red"), write(129, 30, "joint")],
            vec![write(2, 20, "aborted")],
            vec![write(1, 30, "blue")],
            vec![write(1, 5, "red")],
        ];
        let batch = l
            .certify(Mode::Ordered, &requests)
            .unwrap_or_else(|error| panic!("example close: {error:?}"));
        assert_eq!(l.head().slot, self.first_cut + 3, "exactly four positions");
        let verdicts: Vec<_> = batch.outcomes.iter().map(|d| d.verdict).collect();
        assert_eq!(
            verdicts,
            [
                Verdict::Committed,
                Verdict::Conflict,
                Verdict::Committed,
                Verdict::Committed
            ],
            "example decisions"
        );
        self.record(0, self.seed_slot, &requests, &writes, &batch);
        let abort = at(l, 0, self.first_cut + 1);
        assert_eq!(abort.branch, 0);
        assert_eq!(abort.cut.through, self.first_cut + 1);
        assert_eq!(
            text(self.point(l, &abort, 2, Select::Latest)),
            "two red",
            "the aborted put publishes nothing"
        );
        assert_eq!(
            text(self.point(l, &abort, 1, Select::Latest)),
            "red",
            "the first change is visible at the abort cut"
        );
        self.synced(l);
        batch
    }

    /// One ordinary fork of branch 1 from the `first` pin (relative `+2`).
    ///
    /// The pin is re-read through `Read::At` so the fork base is the durable
    /// pin at that position carrying the current policy. The fork position
    /// itself is the first pin at which branch 1 exists, so that is the pin
    /// audited later; it still stops at `first` on the parent.
    pub fn fork<N: Network>(&mut self, l: &mut Leader<N>, first: &View) {
        assert_eq!(first.branch, 0, "fork base branch");
        assert_eq!(
            first.cut.through, self.first_cut,
            "fork base is the first change"
        );
        let base = at(l, 0, first.cut.through);
        assert_eq!(base.cut, first.cut, "stored old view label for the fork");
        assert_eq!(base.branch, first.branch);
        let position = self.commit(l, 61, 0, &base, Action::Fork { child: 1, owner: 1 });
        self.fork_cut = Some(position);
        self.fork_cuts.push(position);
        self.synced(l);
    }

    /// One ordinary `Rule::Erase(7)` on branch 0 after capturing the old raw view.
    pub fn erase<N: Network>(&mut self, l: &mut Leader<N>) {
        let raw = view(l, 0);
        let position = self.commit(l, 62, 0, &raw, Action::Policy(Rule::Erase(7)));
        assert_eq!(
            l.head().policy,
            position,
            "policy revision moves with the erasure"
        );
        self.policy = position;
        self.raw = Some(raw);
        self.synced(l);
    }
}
