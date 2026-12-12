use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::super::fused::FusedStore;
use super::super::{CheckpointStore, MAX_RECORDS, disk};
use super::{Arm, Lane, PERIOD_NS, ROTATE_EVERY};
use crate::ack_trace::{self, AckPhases};
use crate::{Error, Receipt, Result};

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Trace {
    pub(super) arm: Arm,
    pub(super) offers: Vec<Offer>,
    pub(super) rotations: Vec<Rotation>,
    pub(super) newest_generation: Option<u64>,
    pub(super) tip: Option<u64>,
    pub(super) oldest_through: Option<u64>,
    pub(super) elapsed_ns: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Offer {
    pub(super) index: u64,
    pub(super) due_ns: u64,
    pub(super) start_ns: u64,
    pub(super) ack_or_refused_ns: u64,
    pub(super) receipt: Option<Receipt>,
    pub(super) refusal: Option<String>,
    pub(super) journal_bytes: u64,
    pub(super) phases: AckPhases,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Rotation {
    pub(super) after_offer: u64,
    pub(super) start_ns: u64,
    pub(super) end_ns: u64,
    pub(super) checkpoint_bytes: u64,
}

/// Drives one already-opened lane. The caller owns the writer so it survives the
/// measured window for the post-run crash and recovery checks.
pub(super) fn drive(lane: &mut Lane, root: &Path, arm: Arm, offered: u64) -> Trace {
    assert!(
        matches!(
            (lane_arm(lane), arm),
            (Arm::Reference, Arm::Reference) | (Arm::Checkpoint, Arm::Checkpoint)
        ),
        "driver lane does not match the requested arm"
    );

    let requests: Vec<_> = (0..offered).map(super::request).collect();
    let mut offers = Vec::with_capacity(requests.len());
    let mut rotations = Vec::new();
    let mut acknowledged = 0u64;
    let started = Instant::now();

    for (index, request) in requests.iter().enumerate() {
        let index = index as u64;
        let due_ns = index.saturating_mul(PERIOD_NS);
        wait_until(started, due_ns);
        ack_trace::begin();
        let start_ns = elapsed_since(started);
        let result = lane.commit(request);
        let ack_or_refused_ns = elapsed_since(started);
        let phases = ack_trace::finish();

        let (receipt, refusal, journal_bytes) = match result {
            Ok(receipt) => {
                let journal_bytes = match arm {
                    Arm::Reference => 0,
                    Arm::Checkpoint => {
                        let Lane::Checkpoint(store) = lane else {
                            unreachable!("arm and lane already agree")
                        };
                        let tip = store.state.tip;
                        file_bytes(&disk::delta_path(root, tip), "acknowledged delta")
                    }
                    Arm::Fused => {
                        let Lane::Fused(store) = lane else {
                            unreachable!("arm and lane already agree")
                        };
                        store.last_journal_bytes()[0]
                    }
                };
                (Some(receipt), None, journal_bytes)
            }
            Err(Error::Limit(reason)) => (None, Some(reason.to_string()), 0),
            Err(error) => panic!(
                "offer {index} on {} failed outside admission: {error}",
                arm.name()
            ),
        };
        let accepted = receipt.is_some();
        offers.push(Offer {
            index,
            due_ns,
            start_ns,
            ack_or_refused_ns,
            receipt,
            refusal,
            journal_bytes,
            phases,
        });

        if let Lane::Checkpoint(store) = lane {
            assert_tail(store.state, index);
        }
        if accepted {
            acknowledged += 1;
            if matches!(arm, Arm::Checkpoint | Arm::Fused)
                && acknowledged.is_multiple_of(ROTATE_EVERY)
            {
                rotations.push(rotate(lane, root, started, index));
            }
        }
    }

    let (newest_generation, tip, oldest_through) = match lane {
        Lane::Checkpoint(store) => {
            let state = store.state;
            (
                Some(state.newest.generation),
                Some(state.tip),
                Some(state.floor().through),
            )
        }
        Lane::Fused(store) => {
            let state = store.state;
            (
                Some(state.newest.generation),
                Some(state.tip),
                Some(state.floor().through),
            )
        }
        Lane::Reference(_) => (None, None, None),
    };
    let elapsed_ns = elapsed_since(started);
    Trace {
        arm,
        offers,
        rotations,
        newest_generation,
        tip,
        oldest_through,
        elapsed_ns,
    }
}

trait Rotatable {
    fn state(&self) -> disk::State;
    fn checkpoint(&mut self) -> Result<()>;
}

impl Rotatable for CheckpointStore {
    fn state(&self) -> disk::State {
        self.state
    }

    fn checkpoint(&mut self) -> Result<()> {
        CheckpointStore::checkpoint(self)
    }
}

impl Rotatable for FusedStore {
    fn state(&self) -> disk::State {
        self.state
    }

    fn checkpoint(&mut self) -> Result<()> {
        FusedStore::checkpoint(self)
    }
}

fn rotate(lane: &mut Lane, root: &Path, started: Instant, after_offer: u64) -> Rotation {
    match lane {
        Lane::Checkpoint(store) => rotate_with(store.as_mut(), root, started, after_offer),
        Lane::Fused(store) => rotate_with(store.as_mut(), root, started, after_offer),
        Lane::Reference(_) => panic!("rotation requested on a reference lane"),
    }
}

fn rotate_with(
    store: &mut impl Rotatable,
    root: &Path,
    started: Instant,
    after_offer: u64,
) -> Rotation {
    let before = store.state().newest.generation;
    let tip = store.state().tip;
    let expected = before
        .checked_add(1)
        .expect("checkpoint generation space exhausted");
    let start_ns = elapsed_since(started);
    let result = store.checkpoint();
    let end_ns = elapsed_since(started);
    result.unwrap_or_else(|error| {
        panic!("checkpoint rotation after offer {after_offer} failed: {error}")
    });

    let state = store.state();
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

fn lane_arm(lane: &Lane) -> Arm {
    match lane {
        Lane::Reference(_) => Arm::Reference,
        Lane::Checkpoint(_) => Arm::Checkpoint,
        Lane::Fused(_) => Arm::Fused,
    }
}

pub(super) fn wait_until(started: Instant, due_ns: u64) {
    let due = started + Duration::from_nanos(due_ns);
    if let Some(delay) = due.checked_duration_since(Instant::now()) {
        thread::sleep(delay);
    }
}

pub(super) fn elapsed_since(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX)
}

fn file_bytes(path: &Path, what: &str) -> u64 {
    fs::metadata(path)
        .unwrap_or_else(|error| panic!("cannot stat {what} at {}: {error}", path.display()))
        .len()
}
