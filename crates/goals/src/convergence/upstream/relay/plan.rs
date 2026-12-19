use super::{
    HELPERS, INPUT_PACKETS, NODES, PACKET_BYTES, PACKETS_PER_HELPER, RelayError, Result,
    TARGET_ROWS,
};
use crate::canonical::{is_sha256, sha256_hex};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestWire {
    layout: String,
    digests: Vec<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedManifest {
    anchor: String,
    digests: Vec<Vec<String>>,
}

impl TrustedManifest {
    pub fn from_anchored_bytes(bytes: &[u8], anchor: &str) -> Result<Self> {
        if !is_sha256(anchor) {
            return Err(RelayError::Manifest(
                "manifest anchor is not lowercase SHA-256".into(),
            ));
        }
        if sha256_hex(bytes).as_str() != anchor {
            return Err(RelayError::Manifest("manifest anchor changed".into()));
        }
        let wire: ManifestWire = serde_json::from_slice(bytes)
            .map_err(|error| RelayError::Manifest(format!("manifest JSON: {error}")))?;
        if wire.layout.as_str() != "Array8" {
            return Err(RelayError::Manifest(format!(
                "manifest layout is {}, not Array8",
                wire.layout
            )));
        }
        if wire.digests.len() != NODES || wire.digests.iter().any(|rows| rows.len() != TARGET_ROWS)
        {
            return Err(RelayError::Manifest(
                "manifest must contain 8 nodes of 16 rows".into(),
            ));
        }
        if wire
            .digests
            .iter()
            .flatten()
            .any(|digest| !is_sha256(digest))
        {
            return Err(RelayError::Manifest(
                "manifest contains a non-SHA-256 row digest".into(),
            ));
        }
        Ok(Self {
            anchor: anchor.to_string(),
            digests: wire.digests,
        })
    }

    pub fn anchor(&self) -> &str {
        &self.anchor
    }

    pub fn digest(&self, node: usize, row: usize) -> Result<&str> {
        if node >= NODES || row >= TARGET_ROWS {
            return Err(RelayError::Manifest(format!(
                "manifest coordinate {node}/{row} is out of range"
            )));
        }
        Ok(&self.digests[node][row])
    }

    pub fn check_packet(&self, node: usize, row: usize, bytes: &[u8]) -> Result<()> {
        if node >= NODES || row >= TARGET_ROWS {
            return Err(RelayError::Manifest(format!(
                "packet coordinate {node}/{row} is out of range"
            )));
        }
        if bytes.len() != PACKET_BYTES {
            return Err(RelayError::Corrupt(format!(
                "packet {node}/{row} is {} bytes, not {PACKET_BYTES}",
                bytes.len()
            )));
        }
        if sha256_hex(bytes).as_str() != self.digests[node][row].as_str() {
            return Err(RelayError::Corrupt(format!(
                "packet {node}/{row} fails its manifest checksum"
            )));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperatorMatrix {
    coefs: Vec<Vec<u8>>,
    sha256: String,
}

impl OperatorMatrix {
    pub fn new(coefs: Vec<Vec<u8>>) -> Result<Self> {
        if coefs.len() != TARGET_ROWS {
            return Err(RelayError::Operator(format!(
                "operator has {} target rows, not {TARGET_ROWS}",
                coefs.len()
            )));
        }
        for (target, line) in coefs.iter().enumerate() {
            if line.len() != INPUT_PACKETS {
                return Err(RelayError::Operator(format!(
                    "operator row {target} has {} coefficients, not {INPUT_PACKETS}",
                    line.len()
                )));
            }
            if line.iter().all(|&coefficient| coefficient == 0) {
                return Err(RelayError::Operator(format!(
                    "operator row {target} has no nonzero coefficient"
                )));
            }
        }
        let mut raw = Vec::with_capacity(TARGET_ROWS * INPUT_PACKETS);
        for line in &coefs {
            raw.extend_from_slice(line);
        }
        Ok(Self {
            coefs,
            sha256: sha256_hex(&raw),
        })
    }

    pub fn coefs(&self) -> &[Vec<u8>] {
        &self.coefs
    }

    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    pub fn total_nonzero(&self) -> usize {
        self.coefs
            .iter()
            .map(|line| line.iter().filter(|&&value| value != 0).count())
            .sum()
    }

    pub fn nonzero_for_slots(&self, slots: &[usize]) -> Result<usize> {
        if slots.iter().any(|slot| *slot >= HELPERS) {
            return Err(RelayError::Operator(
                "operator slot index is out of range".into(),
            ));
        }
        let mut total = 0usize;
        for line in &self.coefs {
            for &slot in slots {
                let start = slot * PACKETS_PER_HELPER;
                total += line[start..start + PACKETS_PER_HELPER]
                    .iter()
                    .filter(|&&value| value != 0)
                    .count();
            }
        }
        Ok(total)
    }

    pub fn max_row_weight(&self) -> usize {
        self.coefs
            .iter()
            .map(|line| line.iter().filter(|&&value| value != 0).count())
            .max()
            .unwrap_or(0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedPlan {
    plan_sha256: String,
    manifest: TrustedManifest,
    operator_sha256: String,
}

impl TrustedPlan {
    pub fn new(
        plan_sha256: &str,
        manifest: TrustedManifest,
        operator: &OperatorMatrix,
    ) -> Result<Self> {
        if !is_sha256(plan_sha256) {
            return Err(RelayError::Invalid(
                "plan anchor is not lowercase SHA-256".into(),
            ));
        }
        Ok(Self {
            plan_sha256: plan_sha256.to_string(),
            manifest,
            operator_sha256: operator.sha256().to_string(),
        })
    }

    pub fn from_anchored_plan(
        plan_bytes: &[u8],
        plan_anchor: &str,
        manifest: TrustedManifest,
        operator: &OperatorMatrix,
    ) -> Result<Self> {
        if !is_sha256(plan_anchor) || sha256_hex(plan_bytes).as_str() != plan_anchor {
            return Err(RelayError::Invalid(
                "anchored plan bytes do not match the plan anchor".into(),
            ));
        }
        Self::new(plan_anchor, manifest, operator)
    }

    pub fn plan_sha256(&self) -> &str {
        &self.plan_sha256
    }

    pub fn manifest(&self) -> &TrustedManifest {
        &self.manifest
    }

    pub fn manifest_sha256(&self) -> &str {
        self.manifest.anchor()
    }

    pub fn operator_sha256(&self) -> &str {
        &self.operator_sha256
    }
}
