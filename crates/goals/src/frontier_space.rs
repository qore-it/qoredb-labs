//! Joint service envelopes. No resource price constitutes an operating guarantee.
mod cost;
mod ledger;

use crate::{
    GoalError, TaskKey,
    canonical::{is_sha256, sha256_hex},
};
pub use cost::{Bill, Fit, Limits};
pub use ledger::{Card, Flow};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const PB: u128 = 1_000_000_000_000_000;
const M: u128 = 1_000_000;
const DAY: u128 = 86_400;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workload {
    pub bytes: u128,
    pub versions: u128,
    pub postings: u128,
    pub vocabulary: u128,
    pub literal_bytes: u128,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub task: TaskKey,
    pub previous_sha256: String,
    pub payload_bps: u128,
    pub sizes_pb: Vec<u128>,
    pub mix_small: Vec<u128>,
    pub modes: Vec<String>,
    pub width: u128,
    pub reserve_pct: u128,
    pub pending_bytes: u128,
    pub hot_seconds: u128,
    pub repair_seconds: u128,
    pub audit_seconds: u128,
    pub shift_seconds: u128,
    pub rewrite_ppm_day: u128,
    pub erase_ppm_day: u128,
    pub abandoned_ppm: u128,
    pub evidence_bytes: u128,
    pub version_bytes: u128,
    pub private_bytes: u128,
    pub workload: Workload,
    pub posting_bytes: u128,
    pub term_bytes: u128,
    pub scope_runs: u128,
    pub docs_per_run: u128,
    pub visible_bytes: u128,
    pub point_bps: u128,
    pub range_bps: u128,
    pub search_qps: u128,
    pub rank_top: u128,
    pub resident_bytes: u128,
    pub pool_bps_pb: u128,
    pub source_bps_pb: u128,
    pub link_bps_pb: u128,
    pub ingress_bps_pb: u128,
    pub target_bps_pb: u128,
    pub bulk_ns: Vec<u128>,
    pub index_bytes_ns: u128,
    pub seal_ns: Vec<u128>,
    pub flight_ns: Vec<u128>,
    pub decision_cpu_ns: u128,
    pub probe_ns: u128,
    pub qualification_evidence: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub enum Placement {
    Three,
    Pair4,
    Array8,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub enum Architecture {
    Scan,
    Run,
    Side,
    Twin,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub enum Terms {
    None,
    Literal,
    Borrow,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct Design {
    pub architecture: Architecture,
    pub terms: Terms,
    pub indexed: u8,
}
impl Design {
    pub fn clock(self) -> Terms {
        if self.architecture == Architecture::Side {
            Terms::None
        } else {
            self.terms
        }
    }
    pub fn all() -> Vec<Self> {
        let mut out = vec![Self {
            architecture: Architecture::Scan,
            terms: Terms::None,
            indexed: 0,
        }];
        for architecture in [Architecture::Run, Architecture::Side, Architecture::Twin] {
            for terms in [Terms::Borrow, Terms::Literal] {
                out.extend((1..=8).map(|indexed| Self {
                    architecture,
                    terms,
                    indexed,
                }));
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct Scenario {
    /// Zero denotes the all-write, 1,888-byte Span profile.
    pub small: u128,
    pub private: bool,
    pub pb: u128,
    pub placement: Placement,
    pub helper_pct: u128,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Row {
    pub scenario: Scenario,
    pub design: Design,
    pub raw_floor: u128,
    pub limits: Limits,
    pub card: Card,
    pub bill: Bill,
    pub cold: [Fit; 5],
    pub cached: [Fit; 5],
}

#[derive(Debug, Serialize)]
pub struct Summary {
    pub schema: &'static str,
    pub plan_sha256: String,
    pub task: TaskKey,
    pub qualification_evidence: bool,
    pub designs: usize,
    pub scenarios: usize,
    pub rows: usize,
    pub coverage: [&'static str; 5],
    pub cold_fits: [usize; 5],
    pub cached_fits: [usize; 5],
    pub any_design_cold: [usize; 5],
    pub any_design_cached: [usize; 5],
    pub single_lane_ns: u128,
    pub hardware: Vec<Hardware>,
    pub paired_eight: DomainLoss,
}

#[derive(Debug, Serialize)]
pub struct Hardware {
    pub seal_ns: u128,
    pub flight_ns: u128,
    pub edge_ns: u128,
    pub two_round_ns: u128,
}

#[derive(Debug, Serialize)]
pub struct DomainLoss {
    pub paired_sites: u8,
    pub missing_sites: u8,
    pub survivors: u8,
    pub required: u8,
    pub eligible: bool,
}

fn valid_grid(grid: &[u128], min: u128, max: u128) -> bool {
    !grid.is_empty()
        && grid.len() <= 32
        && grid.iter().all(|v| (min..=max).contains(v))
        && grid.iter().collect::<BTreeSet<_>>().len() == grid.len()
}

impl Plan {
    pub fn parse(raw: &[u8]) -> Result<Self, GoalError> {
        let p: Self = serde_json::from_slice(raw)?;
        p.task.validate()?;
        let w = &p.workload;
        if p.schema != "qoredb-goals/frontier-space/v1"
            || !is_sha256(&p.previous_sha256)
            || p.qualification_evidence
            || p.width != 8
            || p.reserve_pct != 20
            || p.payload_bps != 100 * M
            || p.modes != ["Pipeline", "Mixed", "Turn"]
            || p.pending_bytes != M
            || !valid_grid(&p.sizes_pb, 2, 100)
            || p.sizes_pb.len() > 6
            || !valid_grid(&p.mix_small, 200, 1800)
            || p.mix_small.iter().any(|v| v % 200 != 0)
            || !valid_grid(&p.bulk_ns, 1, 10 * M)
            || !valid_grid(&p.seal_ns, 0, 1000 * M)
            || !valid_grid(&p.flight_ns, 0, 1000 * M)
            || p.decision_cpu_ns > 1000 * M
            || p.probe_ns > 10 * M
            || !(1..=1024).contains(&p.index_bytes_ns)
        {
            return Err(GoalError::Invalid(
                "invalid frontier profile, grids or eligibility".into(),
            ));
        }
        if !(1..=10 * M).contains(&w.versions)
            || w.bytes != 472 * w.versions
            || w.vocabulary == 0
            || w.vocabulary > w.postings
            || w.literal_bytes > w.bytes
            || w.postings > w.bytes
            || !(1..=4096).contains(&p.scope_runs)
            || !(1..=65536).contains(&p.docs_per_run)
            || !(1..=p.scope_runs * p.docs_per_run).contains(&p.rank_top)
            || [
                p.evidence_bytes,
                p.version_bytes,
                p.private_bytes,
                p.posting_bytes,
                p.term_bytes,
                p.visible_bytes,
            ]
            .iter()
            .any(|v| !(1..=1024).contains(v))
            || p.index_rate(Terms::Literal) > 8 * p.payload_bps
            || [p.rewrite_ppm_day, p.erase_ppm_day, p.abandoned_ppm]
                .iter()
                .any(|&v| v > M)
            || [p.point_bps, p.range_bps]
                .iter()
                .any(|&v| v > 1000 * 1000 * M)
            || p.search_qps > 100 * M
            || p.resident_bytes > 1000 * PB
            || [
                p.hot_seconds,
                p.repair_seconds,
                p.audit_seconds,
                p.shift_seconds,
            ]
            .iter()
            .any(|s| !(1..=10_000_000).contains(s))
            || [
                p.pool_bps_pb,
                p.source_bps_pb,
                p.link_bps_pb,
                p.ingress_bps_pb,
                p.target_bps_pb,
            ]
            .iter()
            .any(|v| !(M..=1_000_000 * M).contains(v))
        {
            return Err(GoalError::Invalid(
                "invalid or unbounded resource price".into(),
            ));
        }
        Ok(p)
    }

    pub fn hardware(&self) -> Vec<Hardware> {
        self.seal_ns
            .iter()
            .flat_map(|&seal_ns| {
                self.flight_ns.iter().map(move |&flight_ns| Hardware {
                    seal_ns,
                    flight_ns,
                    edge_ns: seal_ns + flight_ns,
                    two_round_ns: 2 * seal_ns + 4 * flight_ns + self.decision_cpu_ns,
                })
            })
            .collect()
    }

    pub fn scenarios(&self) -> Vec<Scenario> {
        let mut profiles = vec![(0, true)];
        for &small in &self.mix_small {
            profiles.extend([(small, false), (small, true)]);
        }
        let mut out = vec![];
        for (small, private) in profiles {
            for &pb in &self.sizes_pb {
                for placement in [Placement::Three, Placement::Pair4, Placement::Array8] {
                    for helper_pct in [100, 25] {
                        out.push(Scenario {
                            small,
                            private,
                            pb,
                            placement,
                            helper_pct,
                        });
                    }
                }
            }
        }
        out
    }
}

pub fn study(
    raw: &[u8],
    mut emit: impl FnMut(&Row) -> Result<(), GoalError>,
) -> Result<Summary, GoalError> {
    let plan = Plan::parse(raw)?;
    let scenarios = plan.scenarios();
    let designs = Design::all();
    let mut summary = Summary {
        schema: "qoredb-goals/frontier-report/v1",
        plan_sha256: sha256_hex(raw),
        task: plan.task.clone(),
        qualification_evidence: false,
        designs: designs.len(),
        scenarios: scenarios.len(),
        rows: scenarios.len() * designs.len(),
        coverage: ["Uniform", "Known", "Surprise", "Rotate", "Withdraw"],
        cold_fits: [0; 5],
        cached_fits: [0; 5],
        any_design_cold: [0; 5],
        any_design_cached: [0; 5],
        hardware: plan.hardware(),
        single_lane_ns: 1888 * plan.width * (100 - plan.reserve_pct) * 10_000_000
            / plan.payload_bps,
        paired_eight: DomainLoss {
            paired_sites: 4,
            missing_sites: 2,
            survivors: 4,
            required: 5,
            eligible: false,
        },
    };
    for scenario in scenarios {
        let mut any = [[false; 5]; 2];
        for &design in &designs {
            let row = plan.price(scenario, design);
            if row.card.repair < 500 * M {
                return Err(GoalError::Invalid(
                    "site replacement below the first-unit requirement".into(),
                ));
            }
            for i in 0..5 {
                summary.cold_fits[i] += usize::from(row.cold[i].fits());
                summary.cached_fits[i] += usize::from(row.cached[i].fits());
                any[0][i] |= row.cold[i].fits();
                any[1][i] |= row.cached[i].fits();
            }
            emit(&row)?;
        }
        for i in 0..5 {
            summary.any_design_cold[i] += usize::from(any[0][i]);
            summary.any_design_cached[i] += usize::from(any[1][i]);
        }
    }
    Ok(summary)
}
