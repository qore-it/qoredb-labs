//! Two visits at most, with enough distinct owners to avoid a
//! second visit to any pending owner in the feedback case.
use super::{DAY, WEEK};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub enum Order {
    Fixed,
    Feedback,
}

// Each first offer waiting for its mate takes a place at the
// boundary. Final pending names compete for the same places.
pub fn fixed(m: u128, r: u128, h: u128, drain: bool) -> u128 {
    assert!(r <= m);
    let t = m + r;
    if drain {
        return t - h.min(r);
    }
    let cold = t.saturating_sub(h);
    cold - h.min(r / 2).min(cold / 2)
}

pub struct Trace {
    pub b: u128,
    pub owners: u128,
    pub dense: u128,
    initial: u128,
    left: u128,
    repeats: u128,
}

impl Trace {
    pub fn new(names: u128, b: u128) -> Self {
        let initial = b + b / 2 + 1;
        let owners = names / initial;
        let left = names % initial;
        let repeats = WEEK.saturating_sub(owners);
        assert!(2 * (initial - b) > b && 2 * (initial - 1 - b) <= b);
        assert!(initial + 2 <= 2 * b && owners >= DAY + repeats);
        // Even allowing no sharing of old pages, the membership
        // and 88 B tape fit the all-sources helper check.
        assert!(512 * (2 * owners + left.div_ceil(b)) + 88 * names <= 144 * names + 512);
        Self {
            b,
            owners,
            dense: names.div_ceil(b),
            initial,
            left,
            repeats,
        }
    }

    pub fn stock(&self, escapes: u128) -> u128 {
        assert!(escapes <= self.owners);
        self.dense.max(2 * (self.owners - escapes))
    }

    pub fn outputs(&self, order: Order, drain: bool, escapes: u128) -> u128 {
        let cold = if drain { WEEK } else { WEEK - DAY };
        // Give away all visits to exempt owners. Removing a repeated
        // owner helps at least as much as removing a once-visited one.
        let m = self.owners.min(WEEK).saturating_sub(escapes);
        let r = self.repeats.saturating_sub(escapes);
        let distinct = match order {
            Order::Fixed => fixed(m, r, DAY, drain),
            Order::Feedback => (m + r).saturating_sub(if drain { 0 } else { DAY }),
        };
        distinct.max(cold.div_ceil(self.b))
    }

    pub fn report(&self) -> Value {
        let words = self.owners + u128::from(self.left != 0);
        let bits = |n: u128| u128::BITS - (n - 1).leading_zeros();
        let old = self.stock(0);
        let forced = self.outputs(Order::Feedback, false, 0);
        let prefix = if words <= 1 << 37 { 37 } else { 40 };
        assert!(words <= 1 << prefix && self.initial + 2 <= 1 << (128 - prefix));
        assert!(self.initial + 2 <= 1 << (64 - prefix));
        let group = self.owners.min(WEEK);
        assert_eq!(group + self.repeats, WEEK);
        let page_bits = bits(old + forced);
        let range_bits = bits(self.b) + bits(self.b + 1);
        let record_bits = page_bits + range_bits;
        let pointer_bytes = (2 * words * u128::from(record_bits)).div_ceil(8);
        let count = if old >= 1 << 38 {
            0
        } else {
            ((1u128 << 38) - old) / forced
        };
        json!({"capacity":self.b,"old_members_per_owner":self.initial,
            "boundary_only_outputs":WEEK-DAY-self.repeats.min(DAY),
            "min_owner_slots":self.initial-self.b,"heavy_owners":self.owners,
            "other_members":self.left,"first_visits":group,"second_visits":self.repeats,
            "left_after_second":2*self.b-self.initial-2,
            "owner_prefix_bits":prefix,"old_pages":old,"dense_pages":self.dense,
            "first_week_page_bits_without_reuse":page_bits,"range_bits":range_bits,
            "literal_two_pointer_bytes":pointer_bytes,"one_seal_per_old_sector":32*old,
            "complete_weeks_before_38bit_wrap_at_this_output_count":count})
    }
}
