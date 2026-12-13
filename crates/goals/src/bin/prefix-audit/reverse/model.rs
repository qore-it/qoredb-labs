//! Frozen mode contracts, reverse labels and tiny two-chain schedules.

use qoredb_goals::envelope::Plan;

pub(super) const INF: u64 = u64::MAX;
const REPLY_NS: u64 = 8_000;
const TURN_NS: u64 = 16_000;
const MIXED_STRIDE: u32 = 4;
pub(super) const MAX_WIDTH: usize = 8;
pub(super) const MAX_JOBS: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mode {
    Solo,
    Cut,
    Fold,
    Stream,
    Pipeline,
    Public,
    Client,
    Turn,
    Mixed,
    Free,
}

impl Mode {
    pub(super) fn parse(name: &str) -> Self {
        match name {
            "Solo" => Self::Solo,
            "Cut" => Self::Cut,
            "Fold" => Self::Fold,
            "Stream" => Self::Stream,
            "Pipeline" => Self::Pipeline,
            "Public" => Self::Public,
            "Client" => Self::Client,
            "Turn" => Self::Turn,
            "Mixed" => Self::Mixed,
            "Free" => Self::Free,
            _ => panic!("unknown prefix mode {name:?}"),
        }
    }

    pub(super) fn width(self, p: &Plan) -> usize {
        match self {
            Self::Solo => 1,
            _ => (p.width as usize).clamp(1, MAX_WIDTH),
        }
    }

    /// Preparation may start at the previous publication start (`close - S`).
    pub(super) fn overlap(self) -> bool {
        matches!(
            self,
            Self::Solo | Self::Pipeline | Self::Public | Self::Client | Self::Turn | Self::Mixed
        )
    }

    /// Wait for the whole group, then serialize every worker job and the step.
    pub(super) fn late(self) -> bool {
        matches!(self, Self::Cut | Self::Fold | Self::Free)
    }

    /// A wave may carry at most one hot member.
    pub(super) fn one_hot(self) -> bool {
        matches!(self, Self::Cut | Self::Public | Self::Client | Self::Turn)
    }

    /// The previous hot close is an explicit release dependency.
    pub(super) fn gates(self) -> bool {
        matches!(self, Self::Public | Self::Client | Self::Turn | Self::Mixed)
    }

    pub(super) fn gap(self) -> u64 {
        match self {
            Self::Client => REPLY_NS,
            Self::Turn | Self::Mixed => REPLY_NS + TURN_NS,
            _ => 0,
        }
    }

    pub(super) fn gated(self, ordinal: u32) -> bool {
        match self {
            Self::Public | Self::Client | Self::Turn => ordinal > 0,
            Self::Mixed => ordinal > 0 && ordinal.is_multiple_of(MIXED_STRIDE),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Corner {
    /// Latest tolerable previous publication close.
    pub(super) c: u64,
    /// Latest tolerable previous hot close, including the mode gap.
    pub(super) h: u64,
    /// Latest tolerable first-bulk publication close.
    pub(super) b: u64,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Spec {
    pub(super) ready: u64,
    pub(super) work: u64,
}

/// Minimal makespan of two FIFO chains available from time zero.  A
/// work-conserving merge is optimal without deadlines, and every non-delay
/// merge has the same finish, so one greedy pass suffices.
pub(super) fn span(a: &[Spec], b: &[Spec]) -> u64 {
    let (mut i, mut j, mut t) = (0usize, 0usize, 0u64);
    while i < a.len() || j < b.len() {
        let ra = a.get(i).map_or(INF, |s| s.ready);
        let rb = b.get(j).map_or(INF, |s| s.ready);
        let next = ra.min(rb);
        if next > t {
            t = next;
        }
        if i < a.len() && a[i].ready <= t {
            t = t.saturating_add(a[i].work);
            i += 1;
        } else {
            t = t.saturating_add(b[j].work);
            j += 1;
        }
    }
    t
}

pub(super) fn add(bucket: &mut Vec<Corner>, cand: Corner, hot: bool, bulk: bool) {
    for old in bucket.iter() {
        if old.c >= cand.c && (!hot || old.h >= cand.h) && (!bulk || old.b >= cand.b) {
            return;
        }
    }
    bucket.retain(|old| {
        !(cand.c >= old.c && (!hot || cand.h >= old.h) && (!bulk || cand.b >= old.b))
    });
    bucket.push(cand);
}

pub(super) fn covers(a: Option<u64>, b: Option<u64>) -> bool {
    match (a, b) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(x), Some(y)) => x >= y,
    }
}
