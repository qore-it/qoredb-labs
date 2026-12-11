//! Expected-workload model backed by the deterministic fixture.
//!
//! Only committed sequences are retained (8 bytes per mixed commit and the
//! fixed initial sequence numbers); payload bytes are regenerated on demand.

use qoredb::CommitRequest;
use serde_json::to_vec;
use sha2::{Digest, Sha256};

use super::fixture::{DIGEST_DOMAIN, EPOCH_BASE, Fixture};
use super::{Result, hex};

#[derive(Clone)]
pub struct ExpectedVersion {
    pub sequence: u64,
    pub event_time: i64,
    pub payload: String,
}

pub struct ExpectedRangeRow {
    pub entity: String,
    pub version: ExpectedVersion,
}

pub struct ExpectedRange {
    pub rows: Vec<ExpectedRangeRow>,
    pub next: Option<String>,
}

pub struct Model {
    fixture: Fixture,
    seq_cycles: Vec<u64>,
    entity_sequences: Vec<Vec<u64>>,
}

impl Model {
    pub fn new(fixture: Fixture) -> Self {
        let mut entity_sequences = vec![Vec::new(); fixture.entities];
        for sequence in 1..=fixture.initial_batches {
            let index = ((sequence - 1) % fixture.entities as u64) as usize;
            entity_sequences[index].push(sequence);
        }
        Self {
            fixture,
            seq_cycles: Vec::new(),
            entity_sequences,
        }
    }

    pub fn fixture(&self) -> &Fixture {
        &self.fixture
    }

    pub fn record_commit(&mut self, sequence: u64, cycle: u64) -> Result<()> {
        let expected = self
            .fixture
            .initial_batches
            .checked_add(self.seq_cycles.len() as u64)
            .and_then(|value| value.checked_add(1))
            .ok_or_else(|| "committed sequence overflows u64".to_string())?;
        if sequence != expected {
            return Err(format!(
                "committed sequence {sequence} is not the next contiguous sequence {expected}"
            ));
        }
        let index = (cycle % self.fixture.entities as u64) as usize;
        self.seq_cycles.push(cycle);
        self.entity_sequences[index].push(sequence);
        Ok(())
    }

    pub fn last_mixed_cycle(&self) -> Option<u64> {
        self.seq_cycles.last().copied()
    }

    pub fn cycle_for_sequence(&self, sequence: u64) -> Option<u64> {
        let offset = sequence.checked_sub(self.fixture.initial_batches + 1)?;
        self.seq_cycles.get(usize::try_from(offset).ok()?).copied()
    }

    pub fn event_time_for_sequence(&self, sequence: u64) -> i64 {
        if sequence <= self.fixture.initial_batches {
            EPOCH_BASE + sequence as i64
        } else {
            match self.cycle_for_sequence(sequence) {
                Some(cycle) => self.fixture.mixed_event_time(cycle),
                None => EPOCH_BASE + sequence as i64,
            }
        }
    }

    pub fn latest_sequence(&self, entity_index: usize, through: u64) -> Option<u64> {
        let list = self.entity_sequences.get(entity_index)?;
        let count = list.partition_point(|sequence| *sequence <= through);
        count.checked_sub(1).map(|index| list[index])
    }

    pub fn temporal_sequence(
        &self,
        entity_index: usize,
        through: u64,
        event_time: i64,
    ) -> Option<u64> {
        let list = self.entity_sequences.get(entity_index)?;
        let count = list.partition_point(|sequence| {
            *sequence <= through && self.event_time_for_sequence(*sequence) <= event_time
        });
        count.checked_sub(1).map(|index| list[index])
    }

    pub fn expected_payload(&self, sequence: u64) -> Result<String> {
        self.fixture
            .payload_for_sequence(sequence, self.cycle_for_sequence(sequence))
    }

    pub fn expected_version(&self, sequence: u64) -> Result<ExpectedVersion> {
        Ok(ExpectedVersion {
            sequence,
            event_time: self.event_time_for_sequence(sequence),
            payload: self.expected_payload(sequence)?,
        })
    }

    pub fn expected_latest(
        &self,
        entity_index: usize,
        through: u64,
    ) -> Result<Option<ExpectedVersion>> {
        match self.latest_sequence(entity_index, through) {
            Some(sequence) => Ok(Some(self.expected_version(sequence)?)),
            None => Ok(None),
        }
    }

    pub fn expected_temporal(
        &self,
        entity_index: usize,
        through: u64,
        event_time: i64,
    ) -> Result<Option<ExpectedVersion>> {
        match self.temporal_sequence(entity_index, through, event_time) {
            Some(sequence) => Ok(Some(self.expected_version(sequence)?)),
            None => Ok(None),
        }
    }

    /// Mirrors the engine's entity-ordered range page for a cut: entities with
    /// no version at the cut are invisible, and a full page reports the last
    /// returned entity as its resume key.
    pub fn expected_range(
        &self,
        through: u64,
        after: Option<&str>,
        rows: usize,
    ) -> Result<ExpectedRange> {
        let mut expected = Vec::new();
        let mut next = None;
        for index in 0..self.fixture.entities {
            let entity = self.fixture.entity(index);
            if after.is_some_and(|cursor| entity.as_str() <= cursor) {
                continue;
            }
            let Some(sequence) = self.latest_sequence(index, through) else {
                continue;
            };
            if expected.len() == rows {
                next = expected
                    .last()
                    .map(|row: &ExpectedRangeRow| row.entity.clone());
                break;
            }
            expected.push(ExpectedRangeRow {
                entity,
                version: self.expected_version(sequence)?,
            });
        }
        Ok(ExpectedRange {
            rows: expected,
            next,
        })
    }

    pub fn expected_request(&self, sequence: u64) -> Result<CommitRequest> {
        if sequence == 0 || sequence > self.fixture.initial_batches {
            if sequence == 0 {
                return Err("sequence zero has no request".into());
            }
            let cycle = self
                .cycle_for_sequence(sequence)
                .ok_or_else(|| format!("sequence {sequence} is beyond the committed prefix"))?;
            Ok(self.fixture.write_request(cycle))
        } else {
            Ok(self.fixture.initial_request(sequence))
        }
    }

    pub fn expected_digest(&self, up_to: u64) -> Result<String> {
        let mut digest = Sha256::new();
        digest.update(DIGEST_DOMAIN);
        for sequence in 1..=up_to {
            let request = self.expected_request(sequence)?;
            let bytes = to_vec(&request).map_err(|error| format!("encode request: {error}"))?;
            digest.update((bytes.len() as u64).to_be_bytes());
            digest.update(&bytes);
        }
        Ok(hex(&digest.finalize()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trend_and_range_follow_committed_sequences() {
        let fixture = Fixture::new(1 << 20, 8, 4, 256, 7).unwrap();
        let mut model = Model::new(fixture);
        model.record_commit(9, 0).unwrap();
        model.record_commit(10, 1).unwrap();
        assert_eq!(model.cycle_for_sequence(10), Some(1));
        assert_eq!(model.latest_sequence(0, 10), Some(9));
        assert_eq!(model.latest_sequence(1, 10), Some(10));
        let range = model.expected_range(10, None, 3).unwrap();
        assert_eq!(range.rows.len(), 3);
        assert!(range.next.is_some());
    }

    #[test]
    fn temporal_selection_uses_effective_time_and_cut() {
        let fixture = Fixture::new(1 << 20, 8, 4, 256, 7).unwrap();
        let mut model = Model::new(fixture);
        model.record_commit(9, 0).unwrap();
        assert_eq!(model.temporal_sequence(0, 9, EPOCH_BASE + 9), Some(9));
        assert_eq!(
            model.temporal_sequence(0, 8, EPOCH_BASE + 9),
            Some(5),
            "a cut below the new commit excludes it"
        );
        assert_eq!(model.temporal_sequence(0, 0, EPOCH_BASE + 9), None);
    }
}
