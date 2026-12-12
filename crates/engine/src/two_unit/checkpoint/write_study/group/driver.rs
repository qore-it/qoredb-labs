use std::fs;
use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use super::super::super::{CheckpointStore, MAX_RECORDS, disk, fused::FusedStore};
use super::super::driver::{Rotation, elapsed_since, wait_until};
use super::super::{Arm, PERIOD_NS, ROTATE_EVERY, request};
use super::Mode;
use crate::ack_trace::{self, AckPhases};
use crate::{CommitRequest, Error, Receipt, Result};

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Trace {
    pub(super) mode: Mode,
    pub(super) period_ns: u64,
    pub(super) offered: u64,
    pub(super) publications: Vec<Publication>,
    pub(super) rotations: Vec<Rotation>,
    pub(super) newest_generation: u64,
    pub(super) tip: u64,
    pub(super) oldest_through: u64,
    pub(super) elapsed_ns: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Publication {
    pub(super) index: u64,
    pub(super) size: u64,
    pub(super) ready_ns: u64,
    pub(super) wait_requested_ns: u64,
    pub(super) start_ns: u64,
    pub(super) end_ns: u64,
    pub(super) receipts: Vec<Receipt>,
    pub(super) refusal: Option<String>,
    pub(super) journal_bytes: Vec<u64>,
    pub(super) phases: AckPhases,
}

/// One already-opened study writer. The checkpoint profiles keep their
/// per-decision journal and root barriers; the fused profile owns one lane.
pub(super) enum Writer<'a> {
    Checkpoint(&'a mut CheckpointStore),
    Fused(&'a mut FusedStore),
}

impl Writer<'_> {
    fn arm(&self) -> Arm {
        match self {
            Self::Checkpoint(_) => Arm::Checkpoint,
            Self::Fused(_) => Arm::Fused,
        }
    }

    fn state(&self) -> disk::State {
        match self {
            Self::Checkpoint(store) => store.state,
            Self::Fused(store) => store.state,
        }
    }

    fn commit(&mut self, request: &CommitRequest) -> Result<Receipt> {
        match self {
            Self::Checkpoint(store) => store.commit(request),
            Self::Fused(store) => store.commit(request),
        }
    }

    fn commit_pair(
        &mut self,
        first: &CommitRequest,
        second: &CommitRequest,
    ) -> Result<[Receipt; 2]> {
        match self {
            Self::Checkpoint(store) => store.commit_pair(first, second),
            Self::Fused(store) => store.commit_pair(first, second),
        }
    }

    fn commit_bundled_pair(
        &mut self,
        first: &CommitRequest,
        second: &CommitRequest,
    ) -> Result<[Receipt; 2]> {
        match self {
            Self::Checkpoint(store) => store.commit_bundled_pair(first, second),
            Self::Fused(_) => panic!("the bundled journal pair requires the checkpoint writer"),
        }
    }

    fn checkpoint(&mut self) -> Result<()> {
        match self {
            Self::Checkpoint(store) => store.checkpoint(),
            Self::Fused(store) => store.checkpoint(),
        }
    }

    fn journal_bytes(&self, mode: Mode, root: &Path, first: u64, size: u64) -> Vec<u64> {
        match self {
            Self::Checkpoint(_) if mode == Mode::Bundle && size == 2 => {
                disk::bundle_replay_sizes(root, first).unwrap().to_vec()
            }
            Self::Checkpoint(_) => (0..size)
                .map(|offset| {
                    file_bytes(
                        &disk::delta_path(root, first + offset),
                        "acknowledged delta",
                    )
                })
                .collect(),
            Self::Fused(store) => store.last_journal_bytes()[..size as usize].to_vec(),
        }
    }
}

/// Drives one already-opened checkpoint writer. The caller keeps the writer
/// alive after the trace so the post-run crash and recovery checks can run.
pub(super) fn drive(writer: &mut Writer<'_>, root: &Path, mode: Mode, offered: u64) -> Trace {
    drive_at(writer, root, mode, offered, PERIOD_NS)
}

/// Drives the same shape without pacing, for the admission cost assay.
pub(super) fn drive_unpaced(
    writer: &mut Writer<'_>,
    root: &Path,
    mode: Mode,
    offered: u64,
) -> Trace {
    drive_at(writer, root, mode, offered, 0)
}

fn drive_at(
    writer: &mut Writer<'_>,
    root: &Path,
    mode: Mode,
    offered: u64,
    period_ns: u64,
) -> Trace {
    assert!(
        matches!(
            (writer.arm(), mode),
            (Arm::Checkpoint, Mode::Single)
                | (Arm::Checkpoint, Mode::Pair)
                | (Arm::Checkpoint, Mode::Bundle)
                | (Arm::Fused, Mode::Fused)
        ),
        "driver writer does not match the requested mode"
    );

    let requests: Vec<CommitRequest> = (0..offered).map(request).collect();
    let mut publications = Vec::with_capacity(requests.len());
    let mut rotations = Vec::new();
    let mut acknowledged = 0u64;
    let started = Instant::now();
    let mut index = 0u64;

    while index < offered {
        let due_ns = index.saturating_mul(period_ns);
        wait_until(started, due_ns);
        let ready_ns = elapsed_since(started);
        let state = writer.state();
        let tail = state.tip - state.floor().through;
        let plan = shape(
            mode,
            acknowledged,
            tail,
            due_ns,
            index + 1 < offered,
            ready_ns,
            period_ns,
        );
        wait_until(started, plan.serve_ns);

        ack_trace::begin();
        let start_ns = elapsed_since(started);
        let first = &requests[index as usize];
        let result = match plan.size {
            1 => writer.commit(first).map(|receipt| vec![receipt]),
            2 if mode == Mode::Bundle => writer
                .commit_bundled_pair(first, &requests[index as usize + 1])
                .map(|receipts| receipts.to_vec()),
            2 => writer
                .commit_pair(first, &requests[index as usize + 1])
                .map(|receipts| receipts.to_vec()),
            _ => unreachable!("group size is one or two"),
        };
        let end_ns = elapsed_since(started);
        let phases = ack_trace::finish();

        let (receipts, refusal, journal_bytes) = match result {
            Ok(receipts) => {
                let tip = writer.state().tip;
                let first = tip - plan.size + 1;
                let journal_bytes = writer.journal_bytes(mode, root, first, plan.size);
                (receipts, None, journal_bytes)
            }
            Err(Error::Limit(reason)) => (Vec::new(), Some(reason.to_string()), Vec::new()),
            Err(error) => panic!(
                "publication {index} on {} failed outside admission: {error}",
                mode.name()
            ),
        };

        if receipts.is_empty() {
            assert_eq!(
                writer.state().tip,
                acknowledged,
                "publication {index}: refusal moved the journal tip"
            );
        } else {
            assert_eq!(
                receipts.len() as u64,
                plan.size,
                "publication {index}: receipt count does not match group size"
            );
            assert_eq!(
                writer.state().tip,
                acknowledged + plan.size,
                "publication {index}: acknowledged tip does not match the group"
            );
            assert_tail(writer.state(), index);
            acknowledged += plan.size;
            if acknowledged.is_multiple_of(ROTATE_EVERY) {
                // The last member is the offer whose ACK completed the group.
                rotations.push(rotate(writer, root, started, index + plan.size - 1));
            }
        }

        publications.push(Publication {
            index,
            size: plan.size,
            ready_ns,
            wait_requested_ns: plan.requested_ns,
            start_ns,
            end_ns,
            receipts,
            refusal,
            journal_bytes,
            phases,
        });
        index += plan.size;
    }

    let state = writer.state();
    Trace {
        mode,
        period_ns,
        offered,
        publications,
        rotations,
        newest_generation: state.newest.generation,
        tip: state.tip,
        oldest_through: state.floor().through,
        elapsed_ns: elapsed_since(started),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Shape {
    size: u64,
    requested_ns: u64,
    serve_ns: u64,
}

/// Decides whether the offer due at `due_ns` may wait for its successor. Only
/// an open pair reserves room, and its wait is never longer than one period.
fn shape(
    mode: Mode,
    acknowledged: u64,
    tail: u64,
    due_ns: u64,
    second: bool,
    ready_ns: u64,
    period_ns: u64,
) -> Shape {
    let open =
        mode.pairs() && acknowledged % ROTATE_EVERY + 2 <= ROTATE_EVERY && tail + 2 <= MAX_RECORDS;
    if !open {
        return Shape {
            size: 1,
            requested_ns: 0,
            serve_ns: ready_ns,
        };
    }
    let second_due = due_ns.saturating_add(period_ns);
    if second && second_due <= ready_ns.saturating_add(period_ns) {
        let requested_ns = second_due.saturating_sub(ready_ns);
        return Shape {
            size: 2,
            requested_ns,
            serve_ns: ready_ns.saturating_add(requested_ns),
        };
    }
    Shape {
        size: 1,
        requested_ns: period_ns,
        serve_ns: ready_ns.saturating_add(period_ns),
    }
}

fn rotate(writer: &mut Writer<'_>, root: &Path, started: Instant, after_offer: u64) -> Rotation {
    let before = writer.state().newest.generation;
    let tip = writer.state().tip;
    let expected = before
        .checked_add(1)
        .expect("checkpoint generation space exhausted");
    let start_ns = elapsed_since(started);
    let result = writer.checkpoint();
    let end_ns = elapsed_since(started);
    result.unwrap_or_else(|error| {
        panic!("checkpoint rotation after offer {after_offer} failed: {error}")
    });

    let state = writer.state();
    assert_eq!(
        state.tip, tip,
        "offer {after_offer}: rotation moved the journal tip"
    );
    assert_eq!(
        state.newest.generation, expected,
        "offer {after_offer}: checkpoint generation did not advance by one"
    );
    assert_tail(state, after_offer);
    Rotation {
        after_offer,
        start_ns,
        end_ns,
        checkpoint_bytes: file_bytes(
            &disk::checkpoint_path(root, state.newest.generation),
            "published checkpoint",
        ),
    }
}

fn assert_tail(state: disk::State, index: u64) {
    let tail = state.tip - state.floor().through;
    assert!(
        tail <= MAX_RECORDS,
        "offer {index}: replay tail {tail} exceeds the {MAX_RECORDS}-record cap"
    );
}

fn file_bytes(path: &Path, what: &str) -> u64 {
    fs::metadata(path)
        .unwrap_or_else(|error| panic!("cannot stat {what} at {}: {error}", path.display()))
        .len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_holds_only_an_open_pair_or_the_unpaired_deadline() {
        let due = 4 * PERIOD_NS;
        let p = PERIOD_NS;
        assert_eq!(
            shape(Mode::Single, 0, 0, due, true, due, p),
            Shape {
                size: 1,
                requested_ns: 0,
                serve_ns: due,
            }
        );
        assert_eq!(
            shape(Mode::Pair, 0, 0, due, true, due, p),
            Shape {
                size: 2,
                requested_ns: PERIOD_NS,
                serve_ns: due + PERIOD_NS,
            }
        );
        assert_eq!(
            shape(Mode::Pair, 0, 0, due, true, due + PERIOD_NS, p),
            Shape {
                size: 2,
                requested_ns: 0,
                serve_ns: due + PERIOD_NS,
            }
        );
        assert_eq!(
            shape(Mode::Pair, 0, 0, due, true, due + PERIOD_NS / 2, p),
            Shape {
                size: 2,
                requested_ns: PERIOD_NS / 2,
                serve_ns: due + PERIOD_NS,
            }
        );
        assert_eq!(
            shape(Mode::Pair, 3, 3, due, true, due, p),
            Shape {
                size: 1,
                requested_ns: 0,
                serve_ns: due,
            }
        );
        assert_eq!(
            shape(Mode::Pair, 6, 7, due, true, due, p),
            Shape {
                size: 1,
                requested_ns: 0,
                serve_ns: due,
            }
        );
        assert_eq!(
            shape(Mode::Pair, 0, 0, due, false, due, p),
            Shape {
                size: 1,
                requested_ns: PERIOD_NS,
                serve_ns: due + PERIOD_NS,
            }
        );
        assert_eq!(
            shape(Mode::Pair, 0, 0, due, false, due + PERIOD_NS / 2, p),
            Shape {
                size: 1,
                requested_ns: PERIOD_NS,
                serve_ns: due + PERIOD_NS / 2 + PERIOD_NS,
            }
        );
    }

    #[test]
    fn unpaced_shape_pairs_only_until_a_rotation_boundary() {
        let plan = shape(Mode::Fused, 0, 0, 0, true, 0, 0);
        assert_eq!(
            plan,
            Shape {
                size: 2,
                requested_ns: 0,
                serve_ns: 0,
            }
        );
        let blocked = shape(Mode::Fused, 3, 3, 0, true, 0, 0);
        assert_eq!(
            blocked,
            Shape {
                size: 1,
                requested_ns: 0,
                serve_ns: 0,
            }
        );
    }
}
