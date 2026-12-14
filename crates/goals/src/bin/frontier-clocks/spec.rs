//! Frozen Frontier 029 prices, index charges and sweep axes.
//!
//! `Spec::load` requires the exact frozen plan bytes and then restates every
//! boundary this compiler's arithmetic depends on, so an edited plan cannot
//! pass silently just because the JSON still parses.

use qoredb_goals::TaskKey;
use serde::{Deserialize, Serialize};

pub(super) const SCHEMA: &str = "qoredb-goals/frontier-space/v1";
pub(super) const MODES: [&str; 3] = ["Pipeline", "Mixed", "Turn"];
pub(super) const BULK_NS: [u64; 3] = [13_172, 28_322, 100_160];
pub(super) const PRIMARY: usize = 48;
pub(super) const TRANSFER: usize = 64;
pub(super) const MIX_SMALL: [usize; 7] = [200, 1000, 1800, 400, 800, 1200, 1600];
pub(super) const REPLY_NS: u64 = 8_000;
pub(super) const TURN_NS: u64 = 16_000;
pub(super) const MIXED_STRIDE: u32 = 4;
pub(super) const PROBE_NS: u64 = 32_000;
pub(super) const WIDTH: u32 = 8;
pub(super) const RESERVE_PCT: u32 = 20;
pub(super) const PENDING_BYTES: u64 = 1_000_000;
pub(super) const FRAME_NS: u64 = 10_000_000;
pub(super) const SMALL_BODY: u64 = 1_000;
pub(super) const BULK_BODY: u64 = 100_000;
pub(super) const BULK_PENDING_BYTES: u64 = 512;
pub(super) const WORKLOAD_BYTES: u64 = 724_992;
pub(super) const POSTINGS: u64 = 9_214;
pub(super) const VOCABULARY: u64 = 1_839;
pub(super) const LITERAL_BYTES: u64 = 650_631;
pub(super) const INDEX_BYTES_NS: u64 = 8;
pub(super) const POSTING_BYTES: u64 = 12;
pub(super) const TERM_BYTES: u64 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Family {
    Primary,
    Transfer,
}

impl Family {
    pub(super) const ALL: [Self; 2] = [Self::Primary, Self::Transfer];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Transfer => "transfer",
        }
    }

    pub(super) fn rank(self) -> u8 {
        match self {
            Self::Primary => 0,
            Self::Transfer => 1,
        }
    }

    /// Offset into the frozen `mix_small` ladder.
    pub(super) fn base(self) -> usize {
        match self {
            Self::Primary => 0,
            Self::Transfer => 3,
        }
    }

    pub(super) fn len(self) -> usize {
        match self {
            Self::Primary => PRIMARY,
            Self::Transfer => TRANSFER,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(super) enum Index {
    None,
    Borrow,
    Literal,
}

impl Index {
    pub(super) const ALL: [Self; 3] = [Self::None, Self::Borrow, Self::Literal];
}

#[derive(Clone, Deserialize)]
pub(super) struct Spec {
    pub schema: String,
    pub task: TaskKey,
    pub width: u32,
    pub reserve_pct: u32,
    pub pending_bytes: u64,
    pub mix_small: [usize; 7],
    pub modes: Vec<String>,
    pub bulk_ns: [u64; 3],
    pub probe_ns: u64,
    pub qualification_evidence: bool,
    pub posting_bytes: u64,
    pub term_bytes: u64,
    pub index_bytes_ns: u64,
    pub workload: Workload,
}

#[derive(Clone, Deserialize)]
pub(super) struct Workload {
    pub bytes: u64,
    pub postings: u64,
    pub vocabulary: u64,
    pub literal_bytes: u64,
}

fn changed(what: &str) -> Result<(), String> {
    Err(format!("frozen plan changed: {what}"))
}

impl Spec {
    pub(super) fn load(frozen: &[u8], bytes: &[u8]) -> Result<Self, String> {
        if bytes != frozen {
            return Err("PLAN is not the exact frozen frontier-plan.json bytes".into());
        }
        let spec: Self =
            serde_json::from_slice(bytes).map_err(|error| format!("invalid plan: {error}"))?;
        spec.check()?;
        Ok(spec)
    }

    pub(super) fn check(&self) -> Result<(), String> {
        let modes: Vec<String> = MODES.iter().map(|m| (*m).to_string()).collect();
        let task = qoredb_goals::TaskKey::new("qoredb.multi-pb", "joint-architecture-frontier");
        if self.schema != SCHEMA {
            return changed("schema");
        }
        if self.task != task {
            return changed("task");
        }
        if self.modes != modes {
            return changed("modes");
        }
        if self.width != WIDTH
            || self.reserve_pct != RESERVE_PCT
            || self.pending_bytes != PENDING_BYTES
            || self.probe_ns != PROBE_NS
        {
            return changed("clock, width, reserve or probe");
        }
        if self.bulk_ns != BULK_NS || self.index_bytes_ns != INDEX_BYTES_NS {
            return changed("bulk or index price");
        }
        if self.mix_small != MIX_SMALL {
            return changed("mix ladder");
        }
        if self.qualification_evidence {
            return changed("qualification evidence flag");
        }
        if self.posting_bytes != POSTING_BYTES || self.term_bytes != TERM_BYTES {
            return changed("index entry widths");
        }
        if self.workload.bytes != WORKLOAD_BYTES
            || self.workload.postings != POSTINGS
            || self.workload.vocabulary != VOCABULARY
            || self.workload.literal_bytes != LITERAL_BYTES
        {
            return changed("workload terms");
        }
        Ok(())
    }

    /// Bytes of index charged per successful body, before the 8 B/ns price.
    pub(super) fn numerator(&self, index: Index) -> u64 {
        let shared = self.posting_bytes * self.workload.postings
            + self.term_bytes * self.workload.vocabulary;
        match index {
            Index::None => 0,
            Index::Borrow => shared,
            Index::Literal => shared + self.workload.literal_bytes,
        }
    }

    pub(super) fn index_bytes(&self, index: Index, body: u64) -> u64 {
        let scaled = u128::from(body) * u128::from(self.numerator(index));
        u64::try_from(scaled.div_ceil(u128::from(self.workload.bytes))).unwrap_or(u64::MAX)
    }

    /// `ceil(ceil(body x numerator / 724992) / 8)` nanoseconds before reserve.
    pub(super) fn index_ns(&self, index: Index, body: u64) -> u64 {
        self.index_bytes(index, body).div_ceil(self.index_bytes_ns)
    }

    /// The two optimistic bulk prices also carry 512 B into pending pressure.
    pub(super) fn bulk_extra(&self, bulk_ns: u64) -> u64 {
        if bulk_ns == self.bulk_ns[2] {
            0
        } else {
            BULK_PENDING_BYTES
        }
    }
}

pub(super) fn bulk_offers(small: usize) -> usize {
    10 - small / 200
}
