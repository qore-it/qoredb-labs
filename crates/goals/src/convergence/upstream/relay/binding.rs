use super::plan::TrustedPlan;
use super::{HELPERS, NODES, PACKET_BYTES, PACKETS_PER_HELPER, RelayError, Result, TARGET_ROWS};
use crate::canonical::sha256_hex;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourcePackets {
    helpers: [usize; HELPERS],
    rows: [usize; PACKETS_PER_HELPER],
    packets: Vec<Vec<Vec<u8>>>,
}

impl SourcePackets {
    pub fn new(helpers: &[usize], rows: &[usize], packets: Vec<Vec<Vec<u8>>>) -> Result<Self> {
        if helpers.len() != HELPERS {
            return Err(RelayError::Invalid(format!(
                "expected {HELPERS} surviving helpers, got {}",
                helpers.len()
            )));
        }
        let mut sorted = [0usize; HELPERS];
        for (index, &helper) in helpers.iter().enumerate() {
            if helper >= NODES {
                return Err(RelayError::Invalid(format!(
                    "helper {helper} is out of range"
                )));
            }
            if index > 0 && helper <= sorted[index - 1] {
                return Err(RelayError::Invalid(
                    "helpers must be strictly sorted ascending".into(),
                ));
            }
            sorted[index] = helper;
        }
        if rows.len() != PACKETS_PER_HELPER {
            return Err(RelayError::Invalid(format!(
                "expected {PACKETS_PER_HELPER} selected rows, got {}",
                rows.len()
            )));
        }
        let mut selected = [0usize; PACKETS_PER_HELPER];
        for (index, &row) in rows.iter().enumerate() {
            if row >= TARGET_ROWS {
                return Err(RelayError::Invalid(format!("row {row} is out of range")));
            }
            if index > 0 && row <= selected[index - 1] {
                return Err(RelayError::Invalid(
                    "selected rows must be strictly sorted ascending".into(),
                ));
            }
            selected[index] = row;
        }
        if packets.len() != HELPERS {
            return Err(RelayError::Invalid(format!(
                "expected {HELPERS} helper packet sets, got {}",
                packets.len()
            )));
        }
        for (slot, set) in packets.iter().enumerate() {
            if set.len() != PACKETS_PER_HELPER {
                return Err(RelayError::Invalid(format!(
                    "helper slot {slot} has {} packets, not {PACKETS_PER_HELPER}",
                    set.len()
                )));
            }
            for (index, packet) in set.iter().enumerate() {
                if packet.len() != PACKET_BYTES {
                    return Err(RelayError::Invalid(format!(
                        "helper slot {slot} packet {index} is {} bytes, not {PACKET_BYTES}",
                        packet.len()
                    )));
                }
            }
        }
        Ok(Self {
            helpers: sorted,
            rows: selected,
            packets,
        })
    }

    pub fn helpers(&self) -> [usize; HELPERS] {
        self.helpers
    }

    pub fn rows(&self) -> [usize; PACKETS_PER_HELPER] {
        self.rows
    }

    pub fn packets(&self) -> &[Vec<Vec<u8>>] {
        &self.packets
    }

    pub(super) fn packet(&self, slot: usize, index: usize) -> &[u8] {
        &self.packets[slot][index]
    }

    pub fn base_slot(&self, helper: usize) -> Result<usize> {
        self.helpers
            .iter()
            .position(|&candidate| candidate == helper)
            .ok_or_else(|| {
                RelayError::Unauthorized(format!("helper {helper} is not in the source set"))
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RepairVersion {
    pub generation: u64,
    pub attempt: u64,
    pub cut: u64,
}

impl RepairVersion {
    pub fn new(generation: u64, attempt: u64, cut: u64) -> Self {
        Self {
            generation,
            attempt,
            cut,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepairAuthorization {
    pub plan_sha256: String,
    pub manifest_sha256: String,
    pub target_node: usize,
    pub target: String,
    pub block: String,
    pub source: String,
    pub helpers: [usize; HELPERS],
    pub operator_sha256: String,
    pub generation: u64,
    pub attempt: u64,
    pub cut: u64,
    pub bytes: usize,
}

impl RepairAuthorization {
    pub fn new(
        plan: &TrustedPlan,
        target_node: usize,
        target: &str,
        block: &str,
        source: &str,
        helpers: &[usize],
        version: RepairVersion,
    ) -> Result<Self> {
        if target_node >= NODES {
            return Err(RelayError::Invalid(format!(
                "target node {target_node} is out of range"
            )));
        }
        if target.is_empty() || block.is_empty() || source.is_empty() {
            return Err(RelayError::Invalid(
                "target, block and source identities must be nonempty".into(),
            ));
        }
        if helpers.len() != HELPERS {
            return Err(RelayError::Invalid(format!(
                "authorization needs {HELPERS} helpers, got {}",
                helpers.len()
            )));
        }
        let mut sorted = [0usize; HELPERS];
        for (index, &helper) in helpers.iter().enumerate() {
            if helper >= NODES {
                return Err(RelayError::Invalid(format!(
                    "helper {helper} is out of range"
                )));
            }
            if helper == target_node {
                return Err(RelayError::Unauthorized(
                    "target node cannot also be a contributing helper".into(),
                ));
            }
            if index > 0 && helper <= sorted[index - 1] {
                return Err(RelayError::Invalid(
                    "authorized helpers must be strictly sorted ascending".into(),
                ));
            }
            sorted[index] = helper;
        }
        Ok(Self {
            plan_sha256: plan.plan_sha256().to_string(),
            manifest_sha256: plan.manifest_sha256().to_string(),
            target_node,
            target: target.to_string(),
            block: block.to_string(),
            source: source.to_string(),
            helpers: sorted,
            operator_sha256: plan.operator_sha256().to_string(),
            generation: version.generation,
            attempt: version.attempt,
            cut: version.cut,
            bytes: PACKET_BYTES,
        })
    }

    pub fn matches_plan(&self, plan: &TrustedPlan) -> Result<()> {
        if self.plan_sha256.as_str() != plan.plan_sha256()
            || self.manifest_sha256.as_str() != plan.manifest_sha256()
            || self.operator_sha256.as_str() != plan.operator_sha256()
        {
            return Err(RelayError::Unauthorized(
                "authorization does not match the anchored plan".into(),
            ));
        }
        if self.bytes != PACKET_BYTES {
            return Err(RelayError::Invalid(
                "authorized packet width is not 4096 bytes".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct PartialHeader {
    pub plan_sha256: String,
    pub manifest_sha256: String,
    pub target_node: usize,
    pub target: String,
    pub block: String,
    pub source: String,
    pub helpers: [usize; HELPERS],
    pub donor: usize,
    pub contributors: Vec<usize>,
    pub operator_sha256: String,
    pub generation: u64,
    pub attempt: u64,
    pub cut: u64,
    pub bytes: usize,
}

impl PartialHeader {
    pub(crate) fn bound(
        authority: &RepairAuthorization,
        donor: usize,
        contributors: Vec<usize>,
    ) -> Self {
        Self {
            plan_sha256: authority.plan_sha256.clone(),
            manifest_sha256: authority.manifest_sha256.clone(),
            target_node: authority.target_node,
            target: authority.target.clone(),
            block: authority.block.clone(),
            source: authority.source.clone(),
            helpers: authority.helpers,
            donor,
            contributors,
            operator_sha256: authority.operator_sha256.clone(),
            generation: authority.generation,
            attempt: authority.attempt,
            cut: authority.cut,
            bytes: authority.bytes,
        }
    }
}

fn payload_digest(header: &PartialHeader, rows: &[Vec<u8>]) -> Result<String> {
    let mut bytes = serde_json::to_vec(header).map_err(|e| RelayError::Invalid(e.to_string()))?;
    if bytes.len() + 64 > TARGET_ROWS * 64 {
        return Err(RelayError::Invalid(
            "partial header exceeds the framing budget".into(),
        ));
    }
    bytes.reserve_exact(TARGET_ROWS * PACKET_BYTES);
    for row in rows {
        bytes.extend_from_slice(row);
    }
    Ok(sha256_hex(&bytes))
}

fn check_rows(rows: &[Vec<u8>], bytes: usize) -> Result<()> {
    if bytes != PACKET_BYTES {
        return Err(RelayError::Corrupt(
            "partial packet width is not 4096 bytes".into(),
        ));
    }
    if rows.len() != TARGET_ROWS {
        return Err(RelayError::Corrupt(format!(
            "partial has {} rows, not {TARGET_ROWS}",
            rows.len()
        )));
    }
    if rows.iter().any(|row| row.len() != PACKET_BYTES) {
        return Err(RelayError::Corrupt(format!(
            "partial row is not {PACKET_BYTES} bytes"
        )));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partial {
    pub header: PartialHeader,
    pub rows: Vec<Vec<u8>>,
    pub sha256: String,
}

impl Partial {
    pub fn new(header: PartialHeader, rows: Vec<Vec<u8>>) -> Result<Self> {
        check_rows(&rows, header.bytes)?;
        let sha256 = payload_digest(&header, &rows)?;
        Ok(Self {
            header,
            rows,
            sha256,
        })
    }

    pub fn verify(&self) -> Result<()> {
        check_rows(&self.rows, self.header.bytes)?;
        if payload_digest(&self.header, &self.rows)? != self.sha256 {
            return Err(RelayError::Corrupt(
                "partial payload digest does not match".into(),
            ));
        }
        Ok(())
    }
}
