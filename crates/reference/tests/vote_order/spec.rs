//! Crash points, incremental recheck modes and the decisions a recovered window owes.

use super::workload;
pub(super) use qoredb::quorum::Recheck as Check;
use qoredb::quorum::Verdict;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// Votes are durable; no caller holds an outcome.
    Accepted,
    /// The caller holds the ACK; nothing was flushed.
    Acked,
    /// The precheck returned; no vote, position or reservation exists.
    Prechecked,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Self::Accepted => "after acceptance",
            Self::Acked => "after ACK",
            Self::Prechecked => "after precheck",
        }
    }

    pub(super) fn tag(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Acked => "acked",
            Self::Prechecked => "prechecked",
        }
    }

    /// Whether the crash landed with a durable decision already accepted.
    pub(super) fn durable(self) -> bool {
        self != Self::Prechecked
    }
}

/// The decisions and feed one reconstructed window must produce.
pub(super) struct Shape {
    verdicts: &'static [Verdict],
    events: &'static [u16],
    pub(super) feed: workload::Expected,
}

impl Shape {
    pub(super) fn new(
        verdicts: &'static [Verdict],
        events: &'static [u16],
        feed: workload::Expected,
    ) -> Self {
        Self {
            verdicts,
            events,
            feed,
        }
    }

    pub(super) fn puts() -> Self {
        Self::new(
            &FRESH_VERDICTS,
            &FRESH_EVENTS,
            expected(FRESH_VERDICTS.len()),
        )
    }

    pub(super) fn len(&self) -> usize {
        self.verdicts.len()
    }

    pub(super) fn tip(&self) -> u64 {
        workload::BASE + self.len() as u64
    }

    pub(super) fn decisions(&self) -> impl Iterator<Item = (Verdict, u64, u16)> + '_ {
        (0..self.len()).map(|i| {
            (
                self.verdicts[i],
                workload::BASE + 1 + i as u64,
                self.events[i],
            )
        })
    }
}

static FRESH_VERDICTS: [Verdict; 8] = [Verdict::Committed; 8];
static FRESH_EVENTS: [u16; 8] = [1; 8];

/// The committed positions a crashed window accepted, in order.
pub(super) fn expected(n: usize) -> workload::Expected {
    let mut expected = workload::committed_staged();
    for i in 0..n {
        let key = 10 + (i % 4) as u8;
        expected.push((
            workload::BASE + i as u64 + 1,
            900 + i as u64,
            vec![(key, 900 + (i % 4) as i64, format!("fresh-{key}"))],
        ));
    }
    expected
}
