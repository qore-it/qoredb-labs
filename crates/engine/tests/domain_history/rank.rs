use super::{Row, View};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Hit {
    pub key: usize,
    pub version: u64,
    pub numerator: i64,
    pub denominator: i64,
}

#[derive(Clone, Copy)]
struct Bound {
    numerator: i64,
    denominator: i64,
    inclusive: bool,
}

impl Bound {
    fn allows(self, tokens: i64, docs: i64, upper: bool) -> bool {
        let difference = tokens * self.denominator - docs * self.numerator;
        if difference == 0 {
            self.inclusive
        } else {
            (difference < 0) == upper
        }
    }

    fn tighten(slot: &mut Option<Self>, candidate: Self, upper: bool) {
        if slot.is_none_or(|old| {
            let difference =
                candidate.numerator * old.denominator - old.numerator * candidate.denominator;
            if difference == 0 {
                !candidate.inclusive
            } else {
                (difference < 0) == upper
            }
        }) {
            *slot = Some(candidate);
        }
    }
}

pub(super) struct Region {
    winner: usize,
    row: Row,
    tokens: i64,
    docs: i64,
    lower: Option<Bound>,
    upper: Option<Bound>,
}

impl Region {
    /// Construct once from the verified old ranking, not at the new cut.
    pub fn new(rows: &View, winner: usize) -> Self {
        let row = rows[winner];
        assert!(row.frequency > 0);
        let mut region = Self {
            winner,
            row,
            tokens: 0,
            docs: 0,
            lower: None,
            upper: None,
        };
        for (key, other) in rows.iter().enumerate() {
            region.tokens += other.length;
            region.docs += i64::from(other.live());
            if key == winner || other.frequency == 0 {
                continue;
            }
            let slope = other.frequency - row.frequency;
            let intercept = 3 * (row.frequency * other.length - other.frequency * row.length);
            if slope == 0 {
                assert!(intercept > 0 || (intercept == 0 && winner < key));
                continue;
            }
            let bound = Bound {
                numerator: intercept * slope.signum(),
                denominator: slope.abs(),
                inclusive: winner < key,
            };
            let upper = slope > 0;
            let slot = if upper {
                &mut region.upper
            } else {
                &mut region.lower
            };
            Bound::tighten(slot, bound, upper);
        }
        assert!(region.rescore(0, 0).is_some());
        region
    }

    /// Valid only when the interval preserved every matching version.
    pub fn rescore(&self, delta_tokens: i64, delta_docs: i64) -> Option<Hit> {
        let tokens = self.tokens + delta_tokens;
        let docs = self.docs + delta_docs;
        if docs <= 0
            || tokens < docs
            || self.lower.is_some_and(|b| !b.allows(tokens, docs, false))
            || self.upper.is_some_and(|b| !b.allows(tokens, docs, true))
        {
            return None;
        }
        let numerator = self.row.frequency * 4 * tokens;
        Some(Hit {
            key: self.winner,
            version: self.row.version,
            numerator,
            denominator: numerator + tokens + 3 * self.row.length * docs,
        })
    }
}
