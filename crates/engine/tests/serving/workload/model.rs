//! Shared views, positions and oracle bookkeeping for the serving workload.

use super::Workload;
use qoredb::handoff::branches::{Action, Document, Edit, Request, View, Write};
use qoredb::quorum::{Answer, Batch, Command, Leader, Mode, Network, Read, Transaction, Verdict};

/// One published ordered group, kept for the exact retry after promotion.
pub(super) struct Group {
    pub mode: Mode,
    pub requests: Vec<Transaction>,
    pub batch: Batch,
}

pub(super) fn write(key: u8, time: i64, text: &str) -> Write {
    Write {
        key,
        time,
        edit: Edit::Put(text.into()),
    }
}

/// Visible text of a point answer, empty for a missing, denied or erased one.
pub(super) fn text(document: Option<Document>) -> String {
    document
        .and_then(|doc| doc.edit.text().map(str::to_string))
        .unwrap_or_default()
}

/// The current authorized view of `branch`.
pub(super) fn view<N: Network>(leader: &Leader<N>, branch: u32) -> View {
    match leader.read(branch, Read::View(branch, None)) {
        Ok(Answer::View(view)) => view,
        other => panic!("current view of branch {branch}: {other:?}"),
    }
}

/// The old pin of `branch` at a logical through position, current policy.
pub(super) fn at<N: Network>(leader: &Leader<N>, branch: u32, through: u64) -> View {
    match leader.read(branch, Read::At(branch, through)) {
        Ok(Answer::View(view)) => view,
        other => panic!("cut {branch}@{through}: {other:?}"),
    }
}

/// The base the oracle uses for one accepted position: the same branch and
/// policy, through the position itself, so versions chain sequentially.
fn current(base: &View, position: u64) -> View {
    let mut view = base.clone();
    view.cut.through = position;
    view
}

impl Workload {
    /// Feed one committed update to the independent model.
    pub(super) fn accept(&mut self, position: u64, base: &View, id: u64, writes: &[Write]) {
        self.model.accept(
            position,
            &Request {
                id,
                base: current(base, position),
                action: Action::Update(writes.to_vec()),
            },
        );
    }

    pub(super) fn advance(&mut self, position: u64) {
        self.model.advance(position);
    }

    /// The model has consumed exactly the positions the leader published.
    pub(super) fn synced<N: Network>(&self, leader: &Leader<N>) {
        assert_eq!(
            self.model.through(),
            leader.head().slot,
            "model and leader positions diverged"
        );
    }

    /// Publish one ordinary command from `base` and record its effect.
    pub(super) fn commit<N: Network>(
        &mut self,
        leader: &mut Leader<N>,
        id: u64,
        actor: u32,
        base: &View,
        action: Action,
    ) -> u64 {
        let command = Command {
            actor,
            request: Request {
                id,
                base: base.clone(),
                action,
            },
        };
        let receipt = leader
            .commit(&command)
            .unwrap_or_else(|error| panic!("commit {id}: {error:?}"));
        let position = leader.head().slot;
        assert_eq!(receipt.sequence, position, "commit {id} order");
        match &command.request.action {
            Action::Update(writes) => self.accept(position, base, id, writes),
            _ => self.model.accept(position, &command.request),
        }
        position
    }

    /// Record one published group position by position. Aborted and read-only
    /// decisions keep their position but contribute no version.
    pub(super) fn record(
        &mut self,
        branch: u32,
        base: u64,
        requests: &[Transaction],
        writes: &[Vec<Write>],
        batch: &Batch,
    ) {
        assert_eq!(requests.len(), writes.len());
        assert_eq!(requests.len(), batch.outcomes.len());
        for (ordinal, ((request, writes), decision)) in
            requests.iter().zip(writes).zip(&batch.outcomes).enumerate()
        {
            let position = base + 1 + ordinal as u64;
            assert_eq!(decision.receipt.sequence, position, "reply order");
            if decision.verdict == Verdict::Committed {
                assert_eq!(
                    usize::from(decision.receipt.events),
                    writes.len(),
                    "events of {}",
                    request.id()
                );
                self.accept(position, request.view(), request.id(), writes);
            } else {
                assert_eq!(
                    decision.receipt.events,
                    0,
                    "aborted events of {}",
                    request.id()
                );
                self.advance(position);
            }
            if branch == 0 {
                self.cuts.push(position);
            } else {
                self.fork_cuts.push(position);
            }
        }
        self.groups.push(Group {
            mode: Mode::Ordered,
            requests: requests.to_vec(),
            batch: batch.clone(),
        });
    }
}
