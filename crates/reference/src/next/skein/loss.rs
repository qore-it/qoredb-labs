//! Exhaustive finite loss model for the Skein study.
//!
//! Assumptions kept explicit:
//! - Two lanes, three ordered decision members; the six member/lane cells
//!   are independently valid or invalid (64 masks).
//! - A request is any nonempty subset of the three ordered members (7 masks).
//! - A physical layout is one of the four contiguous subdivisions
//!   `[3]`, `[1+2]`, `[2+1]`, `[1+1+1]` of those members.
//! - A unit is readable from a lane iff every member cell in that unit is
//!   valid. Units containing at least one requested member are demanded.
//! - The original full-triplet check accepts iff some lane is completely
//!   valid. The per-unit demanded check accepts iff every demanded unit has
//!   a readable primary or fallback lane. The per-unit all-unit check does
//!   the same for every unit (allowing mixed lanes across units). The
//!   same-lane check can require just the demand or every member.
//! - A healthy-path observation is a subset of the six member/lane cells
//!   observed valid. It is a certificate iff every assignment to the
//!   unobserved cells still contains a completely valid lane, i.e. at least
//!   one whole lane was observed (ruling out one unobserved fault in each
//!   lane). No other availability evidence is assumed.

const LANES: usize = 2;
const MEMBERS: usize = 3;
const MASKS: u64 = 1 << (LANES * MEMBERS);

const PARTITIONS: [&[&[u8]]; 4] = [
    &[&[0, 1, 2]],
    &[&[0], &[1, 2]],
    &[&[0, 1], &[2]],
    &[&[0], &[1], &[2]],
];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::next) struct Report {
    /// Mask/request/subdivision combinations examined.
    pub cases: u64,
    /// Cases accepted by the original full-triplet check.
    pub whole_ok: u64,
    /// Per subdivision: demanded-only accepts rejected by the original check.
    pub demand_extra: [u64; 4],
    /// Per subdivision: all-unit mixed-lane accepts rejected by the original.
    pub mixed_extra: [u64; 4],
    /// Per subdivision: demanded-only accepts rejected by all-unit checking.
    pub skipped_only: [u64; 4],
    /// Sufficient healthy-path observation subsets of the six cells.
    pub certificates: u64,
    /// Smallest size among those observation subsets.
    pub min_observed: u64,
}

fn cell(mask: u8, lane: usize, member: usize) -> bool {
    mask & (1u8 << (lane * MEMBERS + member)) != 0
}

fn whole(mask: u8) -> bool {
    (0..LANES).any(|lane| (0..MEMBERS).all(|member| cell(mask, lane, member)))
}

fn unit_ok(mask: u8, unit: &[u8], lane: usize) -> bool {
    unit.iter()
        .all(|&member| cell(mask, lane, usize::from(member)))
}

fn requested(unit: &[u8], demand: u8) -> bool {
    unit.iter().any(|&member| demand & (1u8 << member) != 0)
}

fn demand_only(mask: u8, partition: &[&[u8]], demand: u8) -> bool {
    partition
        .iter()
        .filter(|unit| requested(unit, demand))
        .all(|unit| (0..LANES).any(|lane| unit_ok(mask, unit, lane)))
}

fn all_units(mask: u8, partition: &[&[u8]]) -> bool {
    partition
        .iter()
        .all(|unit| (0..LANES).any(|lane| unit_ok(mask, unit, lane)))
}

fn same_lane(mask: u8, partition: &[&[u8]], demand: u8) -> bool {
    (0..LANES).any(|lane| {
        partition
            .iter()
            .filter(|unit| requested(unit, demand))
            .all(|unit| unit_ok(mask, unit, lane))
    })
}

/// True iff every completion of healthy observations keeps a whole lane.
fn entails_whole_lane(observed: u8) -> bool {
    (0..MASKS as u8)
        .filter(|mask| mask & observed == observed)
        .all(whole)
}

pub(in crate::next) fn enumerate() -> Report {
    let mut report = Report::default();
    for mask in 0..MASKS as u8 {
        let whole_accept = whole(mask);
        for demand in 1..(1u8 << MEMBERS) {
            for (index, partition) in PARTITIONS.iter().enumerate() {
                report.cases += 1;
                let demanded = demand_only(mask, partition, demand);
                let all = all_units(mask, partition);
                let same = same_lane(mask, partition, demand);
                assert_eq!(same_lane(mask, partition, 0b111), whole_accept);
                // No silent false rejects: the original check is the most
                // conservative and implies every per-unit or same-lane check.
                assert!(!whole_accept || (demanded && all && same));
                if whole_accept {
                    report.whole_ok += 1;
                }
                if demanded && !whole_accept {
                    report.demand_extra[index] += 1;
                }
                if all && !whole_accept {
                    report.mixed_extra[index] += 1;
                }
                if demanded && !all {
                    report.skipped_only[index] += 1;
                }
            }
        }
    }

    let mut certificates = 0u64;
    let mut min_observed = u64::MAX;
    for observed in 0..MASKS as u8 {
        let sufficient = entails_whole_lane(observed);
        assert_eq!(sufficient, whole(observed));
        if sufficient {
            certificates += 1;
            min_observed = min_observed.min(u64::from(observed.count_ones()));
        }
    }
    report.certificates = certificates;
    report.min_observed = min_observed;
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_counts_are_exhaustive() {
        let report = enumerate();
        assert_eq!(report.cases, 64 * 7 * 4);
        assert_eq!(report.whole_ok, 420);
        assert_eq!(report.demand_extra, [0, 90, 90, 174]);
        assert_eq!(report.mixed_extra, [0, 42, 42, 84]);
        assert_eq!(report.skipped_only, [0, 48, 48, 90]);
        assert_eq!(report.certificates, 15);
        assert_eq!(report.min_observed, 3);
        for index in 0..4 {
            assert_eq!(
                report.demand_extra[index],
                report.mixed_extra[index] + report.skipped_only[index]
            );
        }
        assert_eq!(
            report.demand_extra.iter().sum::<u64>(),
            report.mixed_extra.iter().sum::<u64>() + report.skipped_only.iter().sum::<u64>()
        );
        assert_eq!(
            report.whole_ok + report.demand_extra.iter().sum::<u64>(),
            774
        );
        assert_eq!(
            report.whole_ok + report.mixed_extra.iter().sum::<u64>(),
            588
        );
    }

    #[test]
    fn subdivisions_partition_three_members_contiguously() {
        let repaired: Vec<Vec<u8>> = PARTITIONS
            .iter()
            .map(|units| units.iter().flat_map(|unit| unit.iter().copied()).collect())
            .collect();
        assert_eq!(repaired, vec![vec![0, 1, 2]; 4]);
        assert_eq!(PARTITIONS.map(|units| units.len()), [1, 2, 2, 3]);
    }

    #[test]
    fn policy_relations_and_no_silent_false_rejects() {
        for mask in 0..64u8 {
            let full = whole(mask);
            for demand in 1..8u8 {
                for partition in PARTITIONS {
                    let demanded = demand_only(mask, partition, demand);
                    let all = all_units(mask, partition);
                    let same = same_lane(mask, partition, demand);
                    if full {
                        assert!(demanded && all && same);
                    }
                    if all {
                        assert!(demanded);
                    }
                    if same {
                        assert!(demanded);
                    }
                }
            }
        }
    }

    #[test]
    fn mixed_role_example_and_skipped_neighbour_example() {
        // Lane 0 holds member 0; lane 1 holds members 1 and 2.
        let mixed = 0b110_001u8;
        assert!(!whole(mixed));
        assert!(all_units(mixed, PARTITIONS[1]));
        assert_eq!(
            PARTITIONS[1]
                .iter()
                .map(|u| (0..2).any(|l| unit_ok(mixed, u, l)))
                .collect::<Vec<_>>(),
            vec![true, true]
        );

        // Only demanded member 0 survives; other members are damaged.
        let skipped = 0b000_001u8;
        let demand = 0b0000_0001u8;
        assert!(!whole(skipped));
        assert!(!all_units(skipped, PARTITIONS[3]));
        assert!(demand_only(skipped, PARTITIONS[3], demand));
        assert!(same_lane(skipped, PARTITIONS[3], demand));
        assert!(!same_lane(skipped, PARTITIONS[3], 0b111));
    }

    #[test]
    fn observations_require_a_whole_lane() {
        let mut sufficient_count = 0u64;
        let mut minimum = u64::MAX;
        for observed in 0..64u8 {
            let sufficient = entails_whole_lane(observed);
            assert_eq!(sufficient, whole(observed));
            if sufficient {
                sufficient_count += 1;
                minimum = minimum.min(u64::from(observed.count_ones()));
                for completion in 0..64u8 {
                    if completion & observed == observed {
                        assert!(whole(completion));
                    }
                }
            } else {
                // Each lane has an unobserved member; damage one in each.
                let lane0_gap = (0..3).find(|&m| !cell(observed, 0, m)).unwrap();
                let lane1_gap = (0..3).find(|&m| !cell(observed, 1, m)).unwrap();
                let damaged = !((1u8 << lane0_gap) | (1u8 << (3 + lane1_gap))) & 0x3f;
                assert_eq!(damaged & observed, observed);
                assert!(!whole(damaged));
            }
        }
        assert_eq!(sufficient_count, 15);
        assert_eq!(minimum, 3);
        assert_eq!(sufficient_count, 8 + 8 - 1);
    }
}
