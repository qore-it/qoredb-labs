use super::{Result, check, invalid};
use crate::{
    TaskKey,
    canonical::{is_sha256, sha256_hex},
    frontier_space as frontier,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const FRONTIER: &[u8] = include_bytes!("../../../../docs/research/frontier-plan.json");
pub const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/convergence-protocol.md");

macro_rules! axis {
    ($name:ident,$($variant:ident => $key:literal),+) => {
        #[derive(Debug,Clone,Copy,Eq,PartialEq,PartialOrd,Ord,Deserialize,Serialize)]
        #[serde(rename_all="lowercase")]
        pub enum $name {$($variant),+}
        impl $name {
            pub fn key(self)->&'static str {match self {$(Self::$variant=>$key),+}}
        }
    };
}
axis!(Authority,Indexed=>"indexed", Cells=>"cells",Deposit=>"deposit");
axis!(Placement,Three=>"three",Pair4=>"pair4",Array8=>"array8");
axis!(Serving,Run=>"run",Side=>"side",Twin=>"twin",Scan=>"scan");
axis!(Terms,Borrow=>"borrow",Literal=>"literal",None=>"none");
axis!(Repair,Group=>"group",Unit=>"unit");
axis!(Priority,Foreground=>"foreground",Recovery=>"recovery");

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Device {
    Local,
    Protected,
}

impl Device {
    pub fn ns(self) -> u64 {
        match self {
            Self::Local => 646_641,
            Self::Protected => 32_000,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Coverage {
    Uniform,
    Known,
    Surprise,
    Rotate,
    Withdraw,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub task: TaskKey,
    pub qualification_evidence: bool,
    pub frontier_sha256: String,
    pub protocol_sha256: String,
    pub sources_sha256: String,
    pub experiment_budget: usize,
    pub grid: Grid,
    pub window: Window,
    pub repair: Geometry,
    pub scenarios: Vec<Scenario>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    pub authority: Vec<Authority>,
    pub placement: Vec<Placement>,
    pub serving: Vec<Serving>,
    pub terms: Vec<Terms>,
    pub indexed_eighths: Vec<u8>,
    pub repair: Vec<Repair>,
    pub priority: Vec<Priority>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub useful_bytes: u64,
    pub voter_bytes: u64,
    pub max_positions: u64,
    pub validation_ns: u64,
    pub apply_ns: u64,
    pub flight_ns: u64,
    pub link_gbps: u64,
    pub cells: u64,
    pub cross_owner_pct: u64,
    pub queue_limit_ms: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Geometry {
    pub group_size: u64,
    pub pack_bytes: u64,
    pub prepare_ns: u64,
    pub selector_ns: u64,
    pub metadata_bytes: u64,
    pub locator_bytes: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub id: String,
    pub pb: u64,
    pub small: u64,
    pub device: Device,
    pub helper_pct: u64,
    pub due: u64,
    pub burst_seconds: u64,
    pub burst_pct: u64,
    pub hot_pct: u64,
    pub coverage: Coverage,
    pub capacity_pct: u64,
    pub owners: u64,
    pub lanes: u64,
    pub space_multiple: u64,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Design {
    pub authority: Authority,
    pub placement: Placement,
    pub serving: Serving,
    pub terms: Terms,
    pub eighths: u8,
    pub repair: Repair,
    pub priority: Priority,
}

impl Design {
    pub fn id(self) -> String {
        format!(
            "{}-{}-{}-{}-{}-{}-{}",
            self.authority.key(),
            self.placement.key(),
            self.serving.key(),
            self.terms.key(),
            self.eighths,
            self.repair.key(),
            self.priority.key()
        )
    }
    pub fn features(self) -> [u16; 7] {
        [
            self.authority as u16,
            self.placement as u16,
            self.serving as u16,
            self.terms as u16,
            u16::from(self.eighths),
            self.repair as u16,
            self.priority as u16,
        ]
    }
    pub fn frontier(self) -> frontier::Design {
        frontier::Design {
            architecture: match self.serving {
                Serving::Run => frontier::Architecture::Run,
                Serving::Side => frontier::Architecture::Side,
                Serving::Twin => frontier::Architecture::Twin,
                Serving::Scan => frontier::Architecture::Scan,
            },
            terms: match self.terms {
                Terms::Borrow => frontier::Terms::Borrow,
                Terms::Literal => frontier::Terms::Literal,
                Terms::None => frontier::Terms::None,
            },
            indexed: self.eighths,
        }
    }
}

impl Placement {
    pub fn layout(self) -> (frontier::Placement, u128) {
        match self {
            Self::Three => (frontier::Placement::Three, 3),
            Self::Pair4 => (frontier::Placement::Pair4, 4),
            Self::Array8 => (frontier::Placement::Array8, 8),
        }
    }
}

fn distinct<T: Ord>(items: &[T]) -> bool {
    !items.is_empty() && items.iter().collect::<BTreeSet<_>>().len() == items.len()
}

impl Grid {
    pub(super) fn generate(&self) -> Result<Vec<Design>> {
        check(
            distinct(&self.authority)
                && distinct(&self.placement)
                && distinct(&self.serving)
                && distinct(&self.terms)
                && !self.terms.contains(&Terms::None)
                && distinct(&self.indexed_eighths)
                && distinct(&self.repair)
                && distinct(&self.priority)
                && self.indexed_eighths.iter().all(|n| (1..=8).contains(n)),
            "empty, duplicate or out-of-range architecture axis",
        )?;
        check(
            self.authority.contains(&Authority::Indexed)
                && self.repair.contains(&Repair::Group)
                && self.serving.contains(&Serving::Run)
                && self.priority.contains(&Priority::Foreground),
            "missing indexed outcome or grouped foreground control",
        )?;
        let mut representations = vec![];
        for &serving in &self.serving {
            if serving == Serving::Scan {
                representations.push((serving, Terms::None, 0));
            } else {
                for &terms in &self.terms {
                    for &eighths in &self.indexed_eighths {
                        representations.push((serving, terms, eighths));
                    }
                }
            }
        }
        let mut out = Vec::new();
        for &authority in &self.authority {
            for &placement in &self.placement {
                for &(serving, terms, eighths) in &representations {
                    for &repair in &self.repair {
                        for &priority in &self.priority {
                            out.push(Design {
                                authority,
                                placement,
                                serving,
                                terms,
                                eighths,
                                repair,
                                priority,
                            });
                        }
                    }
                }
            }
        }
        check(
            out.len() <= 512,
            "architecture search exceeds 512 combinations",
        )?;
        out.sort();
        Ok(out)
    }
}

impl Plan {
    pub(super) fn parse(raw: &[u8], sources: &[u8]) -> Result<(Self, frontier::Plan, Vec<Design>)> {
        check(raw.len() <= 65536, "convergence plan exceeds 64 KiB")?;
        let mut p: Self = serde_json::from_slice(raw)?;
        p.task.validate()?;
        check(
            p.schema == "qoredb-goals/convergence-plan/v1"
                && p.task.task == "qoredb.multi-pb"
                && p.task.failure_family == "whole-architecture-convergence"
                && !p.qualification_evidence,
            "wrong convergence scope or evidence claim",
        )?;
        check(
            p.frontier_sha256 == sha256_hex(FRONTIER)
                && p.protocol_sha256 == sha256_hex(PROTOCOL)
                && is_sha256(&p.sources_sha256)
                && p.sources_sha256 == sha256_hex(sources),
            "convergence input pin changed",
        )?;
        let base = frontier::Plan::parse(FRONTIER)?;
        let designs = p.grid.generate()?;
        check(
            (1..=designs.len().min(64)).contains(&p.experiment_budget),
            "invalid acquisition budget",
        )?;
        let w = &p.window;
        let g = &p.repair;
        check(
            w.max_positions == 8
                && w.useful_bytes == 9440
                && w.voter_bytes == 20480
                && (1..=100_000).contains(&w.validation_ns)
                && (1..=1_000_000).contains(&w.apply_ns)
                && (1..=1_000_000).contains(&w.flight_ns)
                && (1..=400).contains(&w.link_gbps)
                && (2..=128).contains(&w.cells)
                && w.cross_owner_pct <= 100
                && (1..=1000).contains(&w.queue_limit_ms),
            "invalid decision window or service assumptions",
        )?;
        check(
            (2..=8192).contains(&g.group_size)
                && g.pack_bytes == 3_637_248
                && g.prepare_ns == 115_644_850
                && g.selector_ns == 7_796_154
                && (4160..=65536).contains(&g.metadata_bytes)
                && (16..=512).contains(&g.locator_bytes),
            "invalid repair geometry or D060/D061 baseline",
        )?;
        let mut seen = BTreeSet::new();
        check(
            (2..=12).contains(&p.scenarios.len())
                && p.scenarios
                    .iter()
                    .any(|s| s.pb == 2 && s.device == Device::Local)
                && p.scenarios.iter().any(|s| s.pb > 2),
            "need the local 2 PB floor and continuing growth",
        )?;
        for s in &p.scenarios {
            if !(1..=40).contains(&s.id.len())
                || !s
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                || !seen.insert(&s.id)
            {
                return Err(invalid("duplicate or invalid scenario"));
            }
            check(
                base.sizes_pb.contains(&u128::from(s.pb))
                    && (s.small == 0 || base.mix_small.contains(&u128::from(s.small)))
                    && (1..=100).contains(&s.helper_pct)
                    && (1..=g.group_size).contains(&s.due)
                    && (1..900).contains(&s.burst_seconds)
                    && (100..=1000).contains(&s.burst_pct)
                    && (1..=100).contains(&s.hot_pct)
                    && (25..=800).contains(&s.capacity_pct)
                    && (1..=128).contains(&s.owners)
                    && (1..=64).contains(&s.lanes)
                    && (1..=128).contains(&s.space_multiple),
                "unbounded scenario or missing work",
            )?;
        }
        p.scenarios.sort_by(|a, b| a.id.cmp(&b.id));
        Ok((p, base, designs))
    }
}
