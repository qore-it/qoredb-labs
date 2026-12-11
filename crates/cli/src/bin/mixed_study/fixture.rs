//! Deterministic fixed initial history and deterministic mixed write inputs.
//!
//! Payload bytes are regenerated from the fixture instead of retained, so the
//! expected workload for any sequence is exact without holding the history in
//! memory. Wide printable ASCII avoids an artificial compression win.

use qoredb::{CommitRequest, MAX_BATCH_BYTES, MAX_VALUE_BYTES, Mutation, Operation};

use super::Result;

pub const EPOCH_BASE: i64 = 1_700_000_000;
pub const DIGEST_DOMAIN: &[u8] = b"qoredb/mixed-study/input/v1\0";
pub const MIN_INITIAL_PAYLOAD: u64 = 256;
pub const MIN_WRITE_PAYLOAD: usize = 128;

const ALPHABET: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789#%&()*+,-./:;<=>?@[]^_`{|}~";

#[derive(Clone)]
pub struct Fixture {
    pub initial_bytes: u64,
    pub initial_batches: u64,
    pub entities: usize,
    pub write_bytes: usize,
    pub seed: u64,
}

impl Fixture {
    pub fn new(
        initial_bytes: u64,
        initial_batches: u64,
        entities: usize,
        write_bytes: usize,
        seed: u64,
    ) -> Result<Self> {
        let fixture = Self {
            initial_bytes,
            initial_batches,
            entities,
            write_bytes,
            seed,
        };
        fixture.validate()?;
        Ok(fixture)
    }

    fn validate(&self) -> Result<()> {
        if self.initial_bytes == 0 {
            return Err("initial history must be at least one byte".into());
        }
        if !(1..=4096).contains(&self.initial_batches) {
            return Err("--initial-batches must be in 1..=4096".into());
        }
        if self.entities == 0 || self.entities as u64 > self.initial_batches {
            return Err("--entities must be in 1..=initial-batches".into());
        }
        let base = self.initial_bytes / self.initial_batches;
        let largest = base + u64::from(!self.initial_bytes.is_multiple_of(self.initial_batches));
        if base < MIN_INITIAL_PAYLOAD {
            return Err(format!(
                "initial bytes / initial batches gives {base} bytes per commit; at least {MIN_INITIAL_PAYLOAD} are required"
            ));
        }
        if largest > MAX_VALUE_BYTES as u64 {
            return Err(format!(
                "largest initial payload {largest} exceeds the engine per-mutation limit {MAX_VALUE_BYTES}"
            ));
        }
        if !(MIN_WRITE_PAYLOAD..=MAX_VALUE_BYTES).contains(&self.write_bytes) {
            return Err(format!(
                "--write-bytes must be in {MIN_WRITE_PAYLOAD}..={MAX_VALUE_BYTES}"
            ));
        }
        let entity = self.entity(0);
        if entity.len() + self.write_bytes > MAX_BATCH_BYTES {
            return Err("write mutation body exceeds the engine batch limit".into());
        }
        Ok(())
    }

    pub fn initial_target_len(&self, sequence: u64) -> usize {
        let base = self.initial_bytes / self.initial_batches;
        let remainder = self.initial_bytes % self.initial_batches;
        (base + u64::from(sequence <= remainder)) as usize
    }

    pub fn entity(&self, index: usize) -> String {
        format!("entity/{index:05}")
    }

    pub fn initial_request(&self, sequence: u64) -> CommitRequest {
        let entity = self.entity(((sequence - 1) % self.entities as u64) as usize);
        let payload = self.initial_payload(sequence, &entity);
        CommitRequest {
            request_id: format!(
                "initial/{}/{}/{:06}",
                self.initial_bytes, self.seed, sequence
            ),
            mutations: vec![Mutation {
                entity,
                event_time: Some(EPOCH_BASE + sequence as i64),
                operation: Operation::Put { payload },
            }],
        }
    }

    pub fn write_request(&self, cycle: u64) -> CommitRequest {
        let entity = self.entity((cycle % self.entities as u64) as usize);
        let payload = self.write_payload(cycle, &entity);
        CommitRequest {
            request_id: format!("mixed/{}/{}/{:06}", self.initial_bytes, self.seed, cycle),
            mutations: vec![Mutation {
                entity,
                event_time: Some(self.mixed_event_time(cycle)),
                operation: Operation::Put { payload },
            }],
        }
    }

    pub fn mixed_event_time(&self, cycle: u64) -> i64 {
        EPOCH_BASE + self.initial_batches as i64 + cycle as i64 + 1
    }

    pub fn initial_payload(&self, sequence: u64, entity: &str) -> String {
        let target = self.initial_target_len(sequence);
        let header = format!("{{\"entity\":\"{entity}\",\"sequence\":{sequence},\"data\":\"");
        let suffix = "\"}";
        let state = self.seed ^ sequence.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x1357_9BDF;
        generate(target, &header, suffix, state)
    }

    pub fn write_payload(&self, cycle: u64, entity: &str) -> String {
        let header = format!("{{\"entity\":\"{entity}\",\"cycle\":{cycle},\"data\":\"");
        let suffix = "\"}";
        let state = self.seed ^ cycle.wrapping_mul(0xD1B5_4A32_D192_ED03) ^ 0x2468_ACE0;
        generate(self.write_bytes, &header, suffix, state)
    }

    /// Payload for a committed sequence. `cycle` is the deterministic mixed
    /// write cycle that produced a sequence above the initial history.
    pub fn payload_for_sequence(&self, sequence: u64, cycle: Option<u64>) -> Result<String> {
        if sequence == 0 {
            return Err("sequence zero has no payload".into());
        }
        if sequence <= self.initial_batches {
            let entity = self.entity(((sequence - 1) % self.entities as u64) as usize);
            Ok(self.initial_payload(sequence, &entity))
        } else {
            let cycle = cycle.ok_or_else(|| format!("sequence {sequence} has no mixed cycle"))?;
            let entity = self.entity((cycle % self.entities as u64) as usize);
            Ok(self.write_payload(cycle, &entity))
        }
    }
}

fn generate(target: usize, header: &str, suffix: &str, state: u64) -> String {
    let body = target.saturating_sub(header.len() + suffix.len());
    let mut out = String::with_capacity(target);
    out.push_str(header);
    let mut state = state;
    for _ in 0..body {
        state = splitmix(state);
        out.push(ALPHABET[((state >> 33) as usize) % ALPHABET.len()] as char);
    }
    while out.len() + suffix.len() < target {
        let index = out.len() % ALPHABET.len();
        out.push(ALPHABET[index] as char);
    }
    out.push_str(suffix);
    out
}

fn splitmix(state: u64) -> u64 {
    let mut z = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_payloads_hit_exact_byte_targets() {
        let fixture = Fixture::new(1 << 20, 8, 4, 256, 7).unwrap();
        let mut total = 0u64;
        for sequence in 1..=8 {
            let request = fixture.initial_request(sequence);
            let payload = request.mutations[0].operation.payload().unwrap();
            assert_eq!(payload.len(), fixture.initial_target_len(sequence));
            assert_eq!(payload.len(), 1 << 17);
            total += payload.len() as u64;
        }
        assert_eq!(total, 1 << 20);
    }

    #[test]
    fn mixed_payload_is_exact_and_distinct() {
        let fixture = Fixture::new(1 << 20, 8, 4, 256, 7).unwrap();
        let first = fixture.write_payload(0, "entity/00000");
        let second = fixture.write_payload(1, "entity/00001");
        assert_eq!(first.len(), 256);
        assert_eq!(second.len(), 256);
        assert_ne!(first, second);
    }

    #[test]
    fn payload_for_sequence_regenerates_the_same_bytes() {
        let fixture = Fixture::new(1 << 20, 8, 4, 256, 7).unwrap();
        let request = fixture.write_request(3);
        let expected = request.mutations[0].operation.payload().unwrap();
        assert_eq!(fixture.payload_for_sequence(11, Some(3)).unwrap(), expected);
    }
}
