//! Replay the public assignment from object order, lengths and names, not reported totals.
use super::*;
use qoredb_goals::GoalError;

const ROWS: [usize; 8] = [0, 9, 10, 3, 12, 5, 6, 15];

#[derive(Default, Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Loads {
    pub ranges: u64,
    pub odd: u64,
    pub buckets: [u64; 8],
    pub slots: [u64; 8],
    pub links: [[u64; 8]; 8],
}

impl Loads {
    pub(crate) fn place(&mut self, mode: &str, name: &str, bytes: u64) -> Result<[usize; 4]> {
        let digest = name
            .get(..4)
            .and_then(|s| u16::from_str_radix(s, 16).ok())
            .ok_or_else(|| GoalError::Invalid("invalid coded object name".into()))?;
        ensure(
            (1..=LIMIT).contains(&bytes),
            "invalid placement object size",
        )?;
        let h = bytes.div_ceil(2);
        let bits = match mode {
            "digest" => usize::from(digest & 15),
            "cycle" | "balanced" => {
                let b = if mode == "cycle" {
                    self.ranges as usize % 8
                } else {
                    (0..8)
                        .min_by_key(|&i| (self.buckets[i], i))
                        .expect("eight rows")
                };
                self.buckets[b] += h;
                ROWS[b]
            }
            _ => return Err(GoalError::Invalid("unknown coded placement".into())),
        };
        let slots: [usize; 4] = std::array::from_fn(|role| {
            let g = (usize::from(digest >> 8) + role) % 4;
            2 * g + ((bits >> g) & 1)
        });
        self.ranges += 1;
        self.odd += bytes % 2;
        for &a in &slots {
            self.slots[a] += h;
            for &b in &slots {
                if a != b {
                    self.links[a][b] += h;
                }
            }
        }
        Ok(slots)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_ordered_group_pair_balances_all_four_links() {
        for mode in ["cycle", "balanced"] {
            let mut s = Loads::default();
            for i in 0..8 {
                s.place(mode, &format!("{:02x}41", i % 4), 101).unwrap();
            }
            assert_eq!(s.odd, 8);
            assert_eq!(s.buckets, [51; 8]);
            assert_eq!(s.slots, [204; 8]);
            for (a, row) in s.links.iter().enumerate() {
                for (b, &n) in row.iter().enumerate() {
                    assert_eq!(n, if a / 2 == b / 2 { 0 } else { 102 });
                }
            }
        }
    }
    #[test]
    fn repeated_heavy_ranges_discriminate_the_rules() {
        let mut cycle = Loads::default();
        let mut weighted = Loads::default();
        for i in 0..64 {
            let size = if i % 8 == 0 { 17117 } else { 1600 };
            cycle.place("cycle", "032e", size).unwrap();
            weighted.place("balanced", "032e", size).unwrap();
        }
        assert_eq!(cycle.links.into_iter().flatten().max(), Some(74872));
        assert_eq!(weighted.links.into_iter().flatten().max(), Some(36318));
        assert!(weighted.place("bad", "1234", 456).is_err());
        assert!(weighted.place("digest", "??", 456).is_err());
        assert!(weighted.place("cycle", "1234", u64::MAX).is_err());
    }
}
