//! Exact integer floor of the routing-bit lower bound for one complete key.

#[derive(Clone)]
struct Big(Vec<u32>);

impl Big {
    fn one() -> Self {
        Self(vec![1])
    }

    fn mul_small(&mut self, factor: u64) {
        let mut carry: u128 = 0;
        for limb in &mut self.0 {
            let value = u128::from(*limb) * u128::from(factor) + carry;
            *limb = value as u32;
            carry = value >> 32;
        }
        while carry != 0 {
            self.0.push(carry as u32);
            carry >>= 32;
        }
    }

    fn div_small_exact(&mut self, divisor: u64) {
        assert!(divisor != 0);
        let mut remainder: u128 = 0;
        for limb in self.0.iter_mut().rev() {
            let value = (remainder << 32) | u128::from(*limb);
            *limb = (value / u128::from(divisor)) as u32;
            remainder = value % u128::from(divisor);
        }
        assert_eq!(remainder, 0, "binomial step must divide exactly");
        while self.0.last() == Some(&0) {
            self.0.pop();
        }
    }

    fn bit_length(&self) -> u64 {
        let Some(&top) = self.0.last() else {
            return 0;
        };
        (self.0.len() as u64 - 1) * 32 + u64::from(32 - top.leading_zeros())
    }
}

/// Conservative integer floor of whole routing bits per complete key.
///
/// Counts answer pairs needed for `depth!` permutations when a fixed pair
/// covers at most `(capacity!)^floor(depth/capacity) * (depth%capacity)!`.
pub fn bits_per_key(depth: u64, capacity: u64) -> u64 {
    if depth <= 1 || capacity == 0 {
        return 0;
    }
    let page = capacity.min(depth);
    let full_pages = depth / page;
    let remainder = depth % page;
    let mut remaining = depth;
    let mut quotient = Big::one();
    for index in 0..=full_pages {
        let take = if index < full_pages { page } else { remainder };
        if take == 0 {
            continue;
        }
        for step in 1..=take {
            quotient.mul_small(remaining - take + step);
            quotient.div_small_exact(step);
        }
        remaining -= take;
    }
    quotient.bit_length().saturating_sub(1)
}
