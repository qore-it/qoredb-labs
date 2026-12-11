//! Deterministic matched workload: fixed batch count, fixed geometry, exact
//! logical byte target per size. The oracle and every mode use this one source.

use qoredb::{CommitRequest, MAX_VALUE_BYTES, Mutation, Operation};
use serde_json::to_vec;
use sha2::{Digest, Sha256};

use super::{Result, hex};

pub const DEFAULT_BATCHES: u64 = 256;
pub const DEFAULT_ENTITIES: usize = 32;
pub const DEFAULT_SEED: u64 = 0x5EED_2026_120B;
pub const EPOCH_BASE: i64 = 1_700_000_000;
pub const DIGEST_DOMAIN_MARKER: &[u8] = b"qoredb/recovery-study/input/v1\0";
const MIN_PAYLOAD_TARGET: u64 = 256;

// Quotes and backslashes are excluded so the payload is valid JSON content
// without escape-driven expansion. A wide printable alphabet has high entropy,
// so LZ4's real savings rule normally rejects it: unlike a repeated literal,
// this does not create an artificial compression win.
const ALPHABET: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789#%&()*+,-./:;<=>?@[]^_`{|}~";

#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub logical_bytes: u64,
    pub batch_count: u64,
    pub entities: usize,
    pub seed: u64,
}

impl Spec {
    pub fn from_mib(mib: u64, batch_count: u64, entities: usize, seed: u64) -> Result<Self> {
        let logical_bytes = mib
            .checked_mul(1024 * 1024)
            .ok_or_else(|| "size overflows u64".to_string())?;
        Self::from_logical(logical_bytes, batch_count, entities, seed)
    }

    pub fn from_logical(
        logical_bytes: u64,
        batch_count: u64,
        entities: usize,
        seed: u64,
    ) -> Result<Self> {
        let spec = Self {
            logical_bytes,
            batch_count,
            entities,
            seed,
        };
        spec.validate()?;
        Ok(spec)
    }

    fn validate(&self) -> Result<()> {
        if self.logical_bytes == 0 {
            return Err("logical byte target must be at least 1".into());
        }
        if !(1..=1024).contains(&self.batch_count) {
            return Err("--batches must be in 1..=1024".into());
        }
        if self.entities == 0 || self.entities as u64 > self.batch_count {
            return Err("--entities must be in 1..=batches".into());
        }
        let base = self.logical_bytes / self.batch_count;
        let largest = base + u64::from(!self.logical_bytes.is_multiple_of(self.batch_count));
        if base < MIN_PAYLOAD_TARGET {
            return Err(format!(
                "logical bytes {} / batches {} gives {} bytes per commit; at least {} are required",
                self.logical_bytes, self.batch_count, base, MIN_PAYLOAD_TARGET
            ));
        }
        if largest > MAX_VALUE_BYTES as u64 {
            return Err(format!(
                "largest payload {} exceeds the engine per-mutation limit {}; increase --batches",
                largest, MAX_VALUE_BYTES
            ));
        }
        Ok(())
    }

    pub fn target_len(&self, sequence: u64) -> usize {
        let base = self.logical_bytes / self.batch_count;
        let remainder = self.logical_bytes % self.batch_count;
        (base + u64::from(sequence <= remainder)) as usize
    }

    pub fn entity(&self, sequence: u64) -> String {
        format!("entity/{:05}", sequence % self.entities as u64)
    }

    pub fn request(&self, sequence: u64) -> Result<CommitRequest> {
        if sequence == 0 || sequence > self.batch_count {
            return Err(format!("sequence {sequence} is outside this workload"));
        }
        let entity = self.entity(sequence);
        let payload = self.payload(sequence, &entity);
        Ok(CommitRequest {
            request_id: self.request_id(sequence),
            mutations: vec![Mutation {
                entity,
                event_time: Some(EPOCH_BASE + sequence as i64),
                operation: Operation::Put { payload },
            }],
        })
    }

    pub fn request_id(&self, sequence: u64) -> String {
        format!("study/{}/{}/{:06}", self.logical_bytes, self.seed, sequence)
    }

    fn payload(&self, sequence: u64, entity: &str) -> String {
        let target = self.target_len(sequence);
        let header = format!("{{\"entity\":\"{entity}\",\"sequence\":{sequence},\"data\":\"");
        let suffix = "\"}";
        let body = target
            .saturating_sub(header.len() + suffix.len())
            .min(target);
        let mut out = String::with_capacity(target);
        out.push_str(&header);
        let mut state =
            self.seed ^ sequence.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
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

    /// SHA-256 over the exact serialized commit inputs, excluding the store's
    /// random store_id. This is the stable input identity the oracle compares.
    pub fn expected_digest(&self) -> Result<String> {
        let mut digest = Sha256::new();
        digest.update(DIGEST_DOMAIN_MARKER);
        for sequence in 1..=self.batch_count {
            let request = self.request(sequence)?;
            let bytes =
                to_vec(&request).map_err(|error| format!("cannot encode request: {error}"))?;
            digest.update((bytes.len() as u64).to_be_bytes());
            digest.update(&bytes);
        }
        Ok(hex(&digest.finalize()))
    }

    pub fn last_sequence_for_entity(&self, index: usize) -> Option<u64> {
        (1..=self.batch_count)
            .rev()
            .find(|sequence| *sequence % self.entities as u64 == index as u64)
    }

    /// A large deterministic request used to hold a write transaction open while
    /// the child is killed before commit, after a clean prefix close/reopen.
    pub fn staging_request(&self) -> CommitRequest {
        let target = 64 * 1024usize;
        let header = "{\"entity\":\"study/staging\",\"data\":\"";
        let suffix = "\"}";
        let mut payload = String::with_capacity(target);
        payload.push_str(header);
        let mut state = self.seed ^ 0xA5A5_5A5A_1234_5678;
        while payload.len() < target - suffix.len() {
            state = splitmix(state);
            payload.push(ALPHABET[((state >> 33) as usize) % ALPHABET.len()] as char);
        }
        payload.push_str(suffix);
        CommitRequest {
            request_id: format!(
                "study/staging/{}/{}/{}",
                self.logical_bytes, self.seed, self.batch_count
            ),
            mutations: vec![Mutation {
                entity: "study/staging".into(),
                event_time: Some(EPOCH_BASE + self.batch_count as i64 + 3),
                operation: Operation::Put { payload },
            }],
        }
    }

    pub fn probe_request(&self) -> CommitRequest {
        let payload = format!(
            "{{\"entity\":\"study/probe\",\"sequence\":{},\"data\":\"{}\"}}",
            self.batch_count + 1,
            "probe/payload/".to_string() + &(0..96).map(|_| 'Q').collect::<String>()
        );
        CommitRequest {
            request_id: format!(
                "study/probe/{}/{}/{}",
                self.logical_bytes, self.seed, self.batch_count
            ),
            mutations: vec![Mutation {
                entity: "study/probe".into(),
                event_time: Some(EPOCH_BASE + self.batch_count as i64 + 2),
                operation: Operation::Put { payload },
            }],
        }
    }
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
    fn payloads_hit_the_exact_target_and_are_not_repeated_literals() {
        let spec = Spec::from_logical(1 << 20, 8, 4, 7).unwrap();
        let mut total = 0u64;
        for sequence in 1..=spec.batch_count {
            let request = spec.request(sequence).unwrap();
            let payload = request.mutations[0].operation.payload().unwrap();
            assert_eq!(payload.len(), spec.target_len(sequence));
            total += payload.len() as u64;
        }
        assert_eq!(total, spec.logical_bytes);
        let first = spec.request(1).unwrap();
        let payload = first.mutations[0].operation.payload().unwrap();
        assert!(!payload.contains("x".repeat(128).as_str()));
        let distinct = payload
            .bytes()
            .filter(|byte| ALPHABET.contains(byte))
            .collect::<std::collections::BTreeSet<_>>();
        assert!(
            distinct.len() > 40,
            "payload should not be one repeated byte"
        );
    }

    #[test]
    fn digest_is_stable_and_ignores_no_store_identity() {
        let spec = Spec::from_logical(1 << 20, 8, 4, 7).unwrap();
        assert_eq!(
            spec.expected_digest().unwrap(),
            spec.expected_digest().unwrap()
        );
    }
}
