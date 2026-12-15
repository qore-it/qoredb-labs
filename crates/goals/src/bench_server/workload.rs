//! Deterministic generated history: every commit writes one distinct entity in
//! a client's own namespace. The same workload yields the same logical payload
//! bytes in either concurrency mode, so the modes can be compared.

use qoredb_goals::GoalError;
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};

use super::protocol::{CommitRequest, Mutation, Operation};

pub(crate) const DATASET_SCHEMA: &str = "qoredb-goals/bench-server-workload/v1";
pub(crate) const SEED: u64 = 0x51a7_1ce0_2026_0001;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Workload {
    pub seed: u64,
    pub clients: usize,
    pub operations: usize,
    pub payload_bytes: usize,
}

impl Workload {
    pub fn validate(&self) -> Result<(), GoalError> {
        if !(1..=64).contains(&self.clients) {
            return Err(GoalError::Invalid("--clients must be 1..=64".into()));
        }
        if !(1..=256).contains(&self.operations) {
            return Err(GoalError::Invalid("--operations must be 1..=256".into()));
        }
        if !(1..=8192).contains(&self.payload_bytes) {
            return Err(GoalError::Invalid(
                "--payload-bytes must be 1..=8192".into(),
            ));
        }
        if self.total_commits() > 4096 {
            return Err(GoalError::Invalid(
                "clients x operations must stay within 4096 commits".into(),
            ));
        }
        Ok(())
    }

    pub fn total_commits(&self) -> usize {
        self.clients * self.operations
    }

    pub fn logical_bytes(&self) -> u64 {
        self.total_commits() as u64 * self.payload_bytes as u64
    }

    pub fn entity(&self, client: usize, op: usize) -> String {
        format!("bench/c{client}/e{op}")
    }

    pub fn request_id(&self, client: usize, op: usize) -> String {
        format!("bench-c{client}-o{op}")
    }

    pub fn payload(&self, client: usize, op: usize) -> String {
        let mut state =
            self.seed ^ ((client as u64) << 32) ^ (op as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut bytes = Vec::with_capacity(self.payload_bytes);
        const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
        for _ in 0..self.payload_bytes {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            bytes.push(ALPHABET[(state >> 33) as usize % ALPHABET.len()]);
        }
        String::from_utf8(bytes).expect("generated payload is ASCII")
    }

    pub fn commit(&self, client: usize, op: usize) -> CommitRequest {
        CommitRequest {
            request_id: self.request_id(client, op),
            mutations: vec![Mutation {
                entity: self.entity(client, op),
                event_time: None,
                operation: Operation::Put {
                    payload: self.payload(client, op),
                },
            }],
        }
    }

    /// Per-client ordered commits. This is the independent oracle.
    pub fn expected(&self) -> Vec<Vec<ExpectedCommit>> {
        (0..self.clients)
            .map(|client| {
                (0..self.operations)
                    .map(|op| ExpectedCommit {
                        client,
                        op,
                        request_id: self.request_id(client, op),
                        entity: self.entity(client, op),
                        payload: self.payload(client, op),
                    })
                    .collect()
            })
            .collect()
    }

    pub fn row(&self) -> crate::bench_server::report::WorkloadRow {
        crate::bench_server::report::WorkloadRow {
            seed: self.seed,
            clients: self.clients,
            operations: self.operations,
            payload_bytes: self.payload_bytes,
            commits: self.total_commits() as u64,
            logical_payload_bytes: self.logical_bytes(),
            fingerprint: self.fingerprint(),
        }
    }

    /// Binds clients, operations, sizes and every generated payload without
    /// retaining the payloads themselves.
    pub fn fingerprint(&self) -> String {
        let mut text = format!(
            "{DATASET_SCHEMA}|{}|{}|{}|{}|",
            self.seed, self.clients, self.operations, self.payload_bytes
        );
        for commits in self.expected() {
            for commit in commits {
                text.push_str(&format!(
                    "{}|{}|{}|{}|{}|",
                    commit.client,
                    commit.op,
                    commit.request_id,
                    commit.entity,
                    sha256_hex(commit.payload.as_bytes())
                ));
            }
        }
        sha256_hex(text.as_bytes())
    }
}

#[derive(Clone, Debug)]
pub struct ExpectedCommit {
    pub client: usize,
    pub op: usize,
    pub request_id: String,
    pub entity: String,
    pub payload: String,
}
