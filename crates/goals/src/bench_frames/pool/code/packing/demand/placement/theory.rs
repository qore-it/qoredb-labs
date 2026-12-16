//! Offline comparisons. No prediction participates in the operator's route choice.
use super::*;
mod hindsight;

#[derive(Default)]
struct Candidate {
    bins: [u64; 16],
    links: [[u64; 4]; 6],
}

impl Candidate {
    fn choose(&mut self, h: u64) -> usize {
        let indices = |mask: usize| {
            [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]
                .map(|(a, b): (usize, usize)| 2 * ((mask >> a) & 1) + ((mask >> b) & 1))
        };
        let mask = (0..16)
            .min_by_key(|&bits| {
                let mut costs = [0; 6];
                for (j, k) in indices(bits).into_iter().enumerate() {
                    costs[j] = self.links[j][k];
                }
                costs.sort_unstable_by(|a, b| b.cmp(a));
                (costs, self.bins[bits], bits)
            })
            .expect("sixteen assignments");
        self.bins[mask] += h;
        for (j, k) in indices(mask).into_iter().enumerate() {
            self.links[j][k] += h;
        }
        mask
    }

    fn peak(&self) -> u64 {
        self.links.iter().flatten().copied().max().unwrap_or(0)
    }
}

pub(super) fn compare(arm: &Arm, sizes: &Sizes, budget: &limits::Budget) -> Result<Value> {
    let inv = &arm.inventory;
    let mut relaxed = Candidate::default();
    let mut actual = [Loads::default(), Loads::default(), Loads::default()];
    let (mut volume, mut largest, mut logical) = (0u64, 0u64, 0u64);
    let mut prefixes = Vec::new();
    let mut halves = Vec::new();
    for (i, (name, end)) in inv.objects.iter().enumerate() {
        let bytes = inv.sizes[*end as usize - 1].1;
        let h = bytes.div_ceil(2);
        halves.push(h);
        logical += sizes.payload_bytes[i] as u64 * WIDTH as u64;
        largest = largest.max(h);
        volume += h;
        let mask = relaxed.choose(h);
        let mut peaks = [0u64; 3];
        for (j, mode) in MODES.iter().enumerate() {
            actual[j].place(mode, name, bytes)?;
            peaks[j] = peak(&actual[j]);
        }
        let floor = hindsight::floor(volume, largest);
        let upper = ((volume + 6 * largest) / 4).min(volume);
        ensure(
            peaks.iter().all(|&p| p >= floor) && relaxed.peak() >= floor && peaks[2] <= upper,
            "prefix violates a physical link bound",
        )?;
        let weighted = &actual[2].buckets;
        ensure(
            weighted.iter().max().unwrap() - weighted.iter().min().unwrap() <= largest,
            "least-loaded assignment exceeded largest-piece spread",
        )?;
        prefixes.push(
            json!({"through":end,"payload_bytes":logical,"shard_bytes":h,
            "peak_bytes":peaks,"floor_bytes":floor,"balanced_upper_bytes":upper,
            "minimax_mask":mask,"minimax_peak_bytes":relaxed.peak()}),
        );
    }
    ensure(
        logical == sizes.logical(),
        "partial logical coverage in placement model",
    )?;
    let lower = hindsight::floor(volume, largest);
    let parity = hindsight::parity_floor(&halves);
    ensure(
        parity >= lower && parity <= peak(&actual[1]).min(peak(&actual[2])),
        "parity row bound contradicted by an installed placement",
    )?;
    let offline = hindsight::witness(&halves, logical, budget)?;
    Ok(
        json!({"order":MODES,"prefixes":prefixes,"bytes_per_group":volume,
        "largest_piece":largest,"lower_bound_bytes":lower,"lower_bound_bps":budget.link_rate(lower,logical)?,
        "parity_lower_bound_bytes":parity,"parity_lower_bound_bps":budget.link_rate(parity,logical)?,
        "offline_model_only":offline,
        "sixteen_way_model_only":{"loads":relaxed.bins,"peak_bytes":relaxed.peak(),
            "peak_bps":budget.link_rate(relaxed.peak(),logical)?}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_sixteen_pattern_choice_is_not_a_load_lower_bound() {
        let mut large = Candidate::default();
        let mut small = Candidate::default();
        for i in 0..64 {
            large.choose(if i % 8 == 0 { 8559 } else { 3910 });
            small.choose(if i % 8 == 0 { 8559 } else { 800 });
        }
        assert_eq!(large.peak(), 75768);
        assert_eq!(small.peak(), 34718);
        assert!(small.peak() > small.bins.into_iter().sum::<u64>().div_ceil(4));
    }
}
