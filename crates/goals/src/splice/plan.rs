use super::cover::{Change, Cover, Kind, Part, Span};
use crate::{GoalError, TaskKey, canonical::sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Access {
    Pinned,
    Missing,
    Withdrawn,
    Foreign,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub task: TaskKey,
    pub base_bytes: u32,
    pub pages: Vec<u32>,
    pub edits: Vec<Change>,
    pub access: Access,
    pub limit_ns: u64,
    pub flight_ns: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Price {
    pub page: u32,
    pub output_bytes: u32,
    pub literal_bytes: u32,
    pub opened_bytes: u64,
    pub inherited_bytes: u64,
    pub proof_bytes: u64,
    pub command_bytes: u64,
    pub body_hashed: u64,
    pub old_merges: u64,
    pub new_merges: u64,
    pub new_nodes: u64,
    pub base_index_bytes: u64,
    pub workspace_bytes: u64,
    pub site_ns: u64,
    pub zero_ns: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct OptionRow {
    pub price: Price,
    pub frontier: Vec<Span>,
    pub eligible: bool,
    pub ready_ns: u64,
    pub max_flight_ns: Option<u64>,
    pub fits: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Report {
    pub schema: String,
    pub task: TaskKey,
    pub plan_sha256: String,
    pub qualification_evidence: bool,
    pub rows: Vec<OptionRow>,
}

fn leaf_ns(bytes: u64) -> u64 {
    bytes.div_ceil(2) + 32 + 128
}

impl Cover {
    fn price(&self, page: u32, edits: usize) -> Price {
        let command_bytes = 96 + 12 * edits as u64 + u64::from(self.inserted);
        let old_merges = self.frontier.len().saturating_sub(1) as u64;
        let new_merges = self.output.len() as u64 - 1;
        let mut new_nodes = new_merges;
        let mut site_ns = leaf_ns(command_bytes) + 128 * (old_merges + new_merges) + 160;
        let (mut opened_bytes, mut inherited_bytes, mut proof_bytes) = (0, 0, 0);
        for (span, _) in &self.frontier {
            let n = u64::from(span.len);
            if span.kind == Kind::Open {
                opened_bytes += n;
                proof_bytes += 4 + n;
                site_ns += leaf_ns(n);
            } else {
                proof_bytes += 48;
                if span.kind == Kind::Keep {
                    inherited_bytes += n;
                }
            }
        }
        let mut body_hashed = opened_bytes;
        for part in &self.output {
            match part {
                Part::Reuse(_) => {}
                Part::Slice { len, .. } | Part::Literal { len, .. } => {
                    new_nodes += 1;
                    body_hashed += u64::from(*len);
                    site_ns += leaf_ns(u64::from(*len));
                }
            }
        }
        let base_index_bytes = 64 * (2 * u64::from(self.root.len.div_ceil(page)) - 1);
        let workspace_bytes = 3 * (proof_bytes + 64 * (new_nodes + old_merges));
        Price {
            page,
            output_bytes: self.after,
            literal_bytes: self.inserted,
            opened_bytes,
            inherited_bytes,
            proof_bytes,
            command_bytes,
            body_hashed,
            old_merges,
            new_merges,
            new_nodes,
            base_index_bytes,
            workspace_bytes,
            site_ns,
            zero_ns: site_ns + proof_bytes.max(command_bytes),
        }
    }
}

pub fn price(base: u32, page: u32, edits: &[Change]) -> Result<Price, String> {
    Ok(Cover::new(base, page, edits)?.price(page, edits.len()))
}

pub fn search(bytes: &[u8]) -> Result<Report, GoalError> {
    let p: Plan = serde_json::from_slice(bytes)?;
    p.task.validate()?;
    if p.schema != "qoredb-goals/splice-space/v1"
        || !(1..=32).contains(&p.pages.len())
        || p.pages.iter().collect::<BTreeSet<_>>().len() != p.pages.len()
        || p.flight_ns > 1_000_000_000_000
        || p.limit_ns > 1_000_000_000_000
    {
        return Err(GoalError::Invalid(
            "invalid splice plan, page list or clock".into(),
        ));
    }
    let mut rows = vec![];
    for page in p.pages {
        let c = Cover::new(p.base_bytes, page, &p.edits).map_err(GoalError::Invalid)?;
        let price = c.price(page, p.edits.len());
        let eligible = c.frontier.is_empty() || p.access == Access::Pinned;
        let ready_ns = price.zero_ns + p.flight_ns;
        let max_flight_ns = p.limit_ns.checked_sub(price.zero_ns).filter(|_| eligible);
        rows.push(OptionRow {
            price,
            frontier: c.frontier.into_iter().map(|s| s.0).collect(),
            eligible,
            ready_ns,
            max_flight_ns,
            fits: eligible && ready_ns <= p.limit_ns,
        });
    }
    Ok(Report {
        schema: "qoredb-goals/splice-space-report/v1".into(),
        task: p.task,
        plan_sha256: sha256_hex(bytes),
        qualification_evidence: false,
        rows,
    })
}
