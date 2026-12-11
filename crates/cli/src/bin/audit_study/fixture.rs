//! Deterministic synthetic history and foreground write inputs.
//!
//! Payload bytes are regenerated from the fixture instead of retained. Wide
//! printable ASCII avoids an artificial compression win, and the canonical
//! input digest covers the exact request identities and payload bytes offered.

use qoredb::{CommitRequest, MAX_BATCH_BYTES, MAX_VALUE_BYTES, Mutation, Operation};
use sha2::{Digest, Sha256};

use super::{Result, hex};

pub const EPOCH_BASE: i64 = 1_700_000_000;
pub const DIGEST_DOMAIN: &[u8] = b"qoredb/audit-study/input/v1\0";
pub const MIN_PAYLOAD_BYTES: usize = 1024;

const ALPHABET: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789#%&()*+,-./:;<=>?@[]^_`{|}~";

#[derive(Clone)]
pub struct Fixture {
    pub initial_transactions: u64,
    pub payload_bytes: usize,
    pub entities: usize,
    pub cycles: u64,
    pub seed: u64,
}

impl Fixture {
    pub fn new(
        initial_transactions: u64,
        payload_bytes: usize,
        entities: usize,
        cycles: u64,
        seed: u64,
    ) -> Result<Self> {
        let fixture = Self {
            initial_transactions,
            payload_bytes,
            entities,
            cycles,
            seed,
        };
        fixture.validate()?;
        Ok(fixture)
    }

    fn validate(&self) -> Result<()> {
        if !(1..=16_384).contains(&self.initial_transactions) {
            return Err("--initial-transactions must be in 1..=16384".into());
        }
        if !(MIN_PAYLOAD_BYTES..=MAX_VALUE_BYTES).contains(&self.payload_bytes) {
            return Err(format!(
                "--payload-bytes must be in {MIN_PAYLOAD_BYTES}..={MAX_VALUE_BYTES}"
            ));
        }
        if self.entities == 0 || self.entities as u64 > self.initial_transactions {
            return Err("--entities must be in 1..=initial-transactions".into());
        }
        if !(1..=10_000).contains(&self.cycles) {
            return Err("--paced-cycles must be in 1..=10000".into());
        }
        let initial_bytes = self
            .initial_transactions
            .checked_mul(self.payload_bytes as u64)
            .ok_or_else(|| "initial history size overflows u64".to_string())?;
        if initial_bytes > 128 * 1024 * 1024 {
            return Err("initial history exceeds the 128 MiB study bound".into());
        }
        let entity = self.entity(0);
        if entity.len() + self.payload_bytes + 64 > MAX_BATCH_BYTES {
            return Err("write mutation body exceeds the engine batch limit".into());
        }
        Ok(())
    }

    pub fn initial_bytes(&self) -> u64 {
        self.initial_transactions
            .saturating_mul(self.payload_bytes as u64)
    }

    pub fn entity(&self, index: usize) -> String {
        format!("entity/{index:05}")
    }

    pub fn event_time(&self, sequence: u64) -> i64 {
        EPOCH_BASE + sequence as i64
    }

    pub fn initial_request(&self, sequence: u64) -> CommitRequest {
        let index = ((sequence - 1) % self.entities as u64) as usize;
        let entity = self.entity(index);
        let payload = self.initial_payload(sequence, &entity);
        CommitRequest {
            request_id: format!(
                "audit/initial/{}/{}/{}/{:06}",
                self.initial_transactions, self.payload_bytes, self.seed, sequence
            ),
            mutations: vec![Mutation {
                entity,
                event_time: Some(self.event_time(sequence)),
                operation: Operation::Put { payload },
            }],
        }
    }

    pub fn write_request(&self, cycle: u64) -> CommitRequest {
        let index = (cycle % self.entities as u64) as usize;
        let entity = self.entity(index);
        let sequence = self.sequence_for_cycle(cycle);
        let payload = self.write_payload(cycle, &entity);
        CommitRequest {
            request_id: format!(
                "audit/window/{}/{}/{}/{:06}",
                self.initial_transactions, self.payload_bytes, self.seed, cycle
            ),
            mutations: vec![Mutation {
                entity,
                event_time: Some(self.event_time(sequence)),
                operation: Operation::Put { payload },
            }],
        }
    }

    pub fn sequence_for_cycle(&self, cycle: u64) -> u64 {
        self.initial_transactions
            .saturating_add(cycle)
            .saturating_add(1)
    }

    pub fn cycle_for_sequence(&self, sequence: u64) -> Option<u64> {
        sequence
            .checked_sub(self.initial_transactions + 1)
            .filter(|cycle| *cycle < self.cycles)
    }

    pub fn initial_payload(&self, sequence: u64, entity: &str) -> String {
        let header = format!("{{\"entity\":\"{entity}\",\"sequence\":{sequence},\"data\":\"");
        let state = self.seed ^ sequence.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x1357_9BDF;
        generate(self.payload_bytes, &header, "\"}", state)
    }

    pub fn write_payload(&self, cycle: u64, entity: &str) -> String {
        let header = format!("{{\"entity\":\"{entity}\",\"cycle\":{cycle},\"data\":\"");
        let state = self.seed ^ cycle.wrapping_mul(0xD1B5_4A32_D192_ED03) ^ 0x2468_ACE0;
        generate(self.payload_bytes, &header, "\"}", state)
    }

    pub fn payload_for_sequence(&self, sequence: u64, cycle: Option<u64>) -> Result<String> {
        if sequence == 0 || sequence > self.sequence_for_cycle(self.cycles.saturating_sub(1)) {
            return Err(format!("sequence {sequence} is outside the fixture"));
        }
        if sequence <= self.initial_transactions {
            let index = ((sequence - 1) % self.entities as u64) as usize;
            Ok(self.initial_payload(sequence, &self.entity(index)))
        } else {
            let cycle = cycle.ok_or_else(|| format!("sequence {sequence} has no window cycle"))?;
            let index = (cycle % self.entities as u64) as usize;
            Ok(self.write_payload(cycle, &self.entity(index)))
        }
    }

    pub fn request_for_sequence(&self, sequence: u64) -> Result<CommitRequest> {
        if sequence == 0 {
            return Err("sequence zero has no request".into());
        }
        if sequence <= self.initial_transactions {
            Ok(self.initial_request(sequence))
        } else {
            let cycle = sequence
                .checked_sub(self.initial_transactions + 1)
                .filter(|cycle| *cycle < self.cycles)
                .ok_or_else(|| format!("sequence {sequence} is beyond the committed plan"))?;
            Ok(self.write_request(cycle))
        }
    }

    /// Canonical SHA-256 of the exact seed and window inputs in sequence order.
    pub fn input_digest(&self) -> Result<String> {
        let mut digest = Sha256::new();
        digest.update(DIGEST_DOMAIN);
        for sequence in 1..=self.initial_transactions {
            update_request(&mut digest, &self.initial_request(sequence));
        }
        for cycle in 0..self.cycles {
            update_request(&mut digest, &self.write_request(cycle));
        }
        Ok(hex(&digest.finalize()))
    }
}

pub fn update_request(digest: &mut Sha256, request: &CommitRequest) {
    update_field(digest, request.request_id.as_bytes());
    digest.update((request.mutations.len() as u64).to_be_bytes());
    for mutation in &request.mutations {
        update_field(digest, mutation.entity.as_bytes());
        match mutation.event_time {
            Some(time) => {
                digest.update([1]);
                digest.update(time.to_be_bytes());
            }
            None => digest.update([0]),
        }
        match &mutation.operation {
            Operation::Put { payload } => {
                digest.update([1]);
                update_field(digest, payload.as_bytes());
            }
            Operation::Restore { payload } => {
                digest.update([2]);
                update_field(digest, payload.as_bytes());
            }
            Operation::Delete { reason } => {
                digest.update([3]);
                update_field(digest, reason.as_bytes());
            }
        }
    }
}

fn update_field(digest: &mut Sha256, bytes: &[u8]) {
    digest.update((bytes.len() as u64).to_be_bytes());
    digest.update(bytes);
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
    fn payloads_hit_the_exact_byte_geometry() {
        let fixture = Fixture::new(4, 32 * 1024, 2, 6, 7).unwrap();
        for sequence in 1..=4 {
            let request = fixture.initial_request(sequence);
            let payload = request.mutations[0].operation.payload().unwrap();
            assert_eq!(payload.len(), 32 * 1024);
        }
        let request = fixture.write_request(0);
        assert_eq!(
            request.mutations[0].operation.payload().unwrap().len(),
            32 * 1024
        );
        assert_eq!(fixture.initial_bytes(), 4 * 32 * 1024);
    }

    #[test]
    fn digest_is_stable_and_sequence_sensitive() {
        let first = Fixture::new(4, 1024, 2, 3, 7).unwrap();
        let second = first.clone();
        assert_eq!(
            first.input_digest().unwrap(),
            second.input_digest().unwrap()
        );
        assert_eq!(first.input_digest().unwrap().len(), 64);
        let other = Fixture::new(4, 1024, 2, 3, 8).unwrap();
        assert_ne!(first.input_digest().unwrap(), other.input_digest().unwrap());
    }

    #[test]
    fn payloads_regenerate_from_sequence() {
        let fixture = Fixture::new(4, 1024, 2, 3, 7).unwrap();
        let request = fixture.write_request(2);
        let payload = request.mutations[0].operation.payload().unwrap();
        assert_eq!(fixture.payload_for_sequence(7, Some(2)).unwrap(), payload);
        assert!(fixture.request_for_sequence(8).is_err());
    }
}
