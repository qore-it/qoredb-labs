use serde::Serialize;

use super::super::report::nearest_rank;

/// Budget for complete publication of one pair, including witness work.
pub(super) const COST_P95_MAX_NS: u64 = 6_000_000;
/// 90% of the 8 ms arrival interval, so rotation and non-sync work fit.
pub(super) const MEAN_SERVICE_MAX_NS: u64 = 7_200_000;

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct PairRecord {
    pub index: u64,
    pub members: u64,
    pub service_ns: u64,
    pub publication_ns: u64,
    pub file_sync_ns: u64,
    pub payload_copy_ns: u64,
    pub payload_ns: u64,
    pub catalog_commit_ns: u64,
    pub redo_encoding_ns: u64,
    pub barrier_calls: u64,
    pub cost_ns: u64,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct CostVerdict {
    pub pass: bool,
    pub p95_cost_ok: bool,
    pub sync_uniform: bool,
    pub mean_service_ok: bool,
    pub p95_cost_ns: Option<u64>,
    pub max_cost_ns: u64,
    pub mean_service_plus_rotation_ns: u64,
    pub sync_counts: Vec<u64>,
}

pub(super) fn cost(
    pairs: &[PairRecord],
    service_ns: u64,
    rotation_ns: u64,
    acks: u64,
) -> CostVerdict {
    let mut costs: Vec<u64> = pairs.iter().map(|pair| pair.cost_ns).collect();
    let max_cost_ns = costs.iter().copied().max().unwrap_or(0);
    let p95_cost_ns = nearest_rank(&mut costs, 95);
    let sync_counts: Vec<u64> = pairs.iter().map(|pair| pair.barrier_calls).collect();
    let sync_uniform = !sync_counts.is_empty() && sync_counts.iter().all(|&calls| calls == 1);
    let p95_cost_ok = p95_cost_ns.is_some_and(|value| value <= COST_P95_MAX_NS);
    let mean_service_ok = acks > 0
        && u128::from(service_ns) + u128::from(rotation_ns)
            <= u128::from(MEAN_SERVICE_MAX_NS) * u128::from(acks);
    let mean_service_plus_rotation_ns = if acks == 0 {
        u64::MAX
    } else {
        u64::try_from((u128::from(service_ns) + u128::from(rotation_ns)) / u128::from(acks))
            .unwrap_or(u64::MAX)
    };
    CostVerdict {
        pass: !pairs.is_empty() && p95_cost_ok && sync_uniform && mean_service_ok,
        p95_cost_ok,
        sync_uniform,
        mean_service_ok,
        p95_cost_ns,
        max_cost_ns,
        mean_service_plus_rotation_ns,
        sync_counts,
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct AckWindow {
    pub due_ns: u64,
    pub ack_ns: u64,
}

/// Offers that were due strictly before `boundary_ns` and had not returned an
/// ACK when the boundary arrived. A decision due exactly at the boundary is
/// credited to the next window.
pub(super) fn queue_depth(windows: &[AckWindow], boundary_ns: u64) -> u64 {
    windows
        .iter()
        .filter(|window| window.due_ns < boundary_ns && window.ack_ns > boundary_ns)
        .count() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(cost_ns: u64, barrier_calls: u64) -> PairRecord {
        PairRecord {
            index: 0,
            members: 2,
            service_ns: cost_ns,
            publication_ns: cost_ns,
            file_sync_ns: 1,
            payload_copy_ns: 0,
            payload_ns: 1,
            catalog_commit_ns: 1,
            redo_encoding_ns: 1,
            barrier_calls,
            cost_ns,
        }
    }

    fn baseline() -> Vec<PairRecord> {
        (0..16).map(|_| pair(5_000_000, 1)).collect()
    }

    #[test]
    fn cost_gate_admits_the_frozen_envelope() {
        let pairs = baseline();
        // 10 ms of service per pair over two ACKs is 5 ms/ACK; 4 ms of
        // rotation per pair adds 2 ms/ACK for a 7 ms mean.
        let verdict = cost(&pairs, 16 * 10_000_000, 16 * 4_000_000, 32);
        assert!(verdict.pass);
        assert!(verdict.p95_cost_ok && verdict.sync_uniform && verdict.mean_service_ok);
        assert_eq!(verdict.p95_cost_ns, Some(5_000_000));
        assert_eq!(verdict.mean_service_plus_rotation_ns, 7_000_000);
    }

    #[test]
    fn cost_gate_refuses_a_publication_over_six_milliseconds() {
        let mut pairs = baseline();
        pairs[15] = pair(6_000_001, 1);
        let verdict = cost(&pairs, 16 * 10_000_000, 0, 32);
        assert!(!verdict.pass);
        assert!(!verdict.p95_cost_ok);
        assert_eq!(verdict.p95_cost_ns, Some(6_000_001));
    }

    #[test]
    fn cost_gate_accepts_exactly_six_milliseconds() {
        let mut pairs = baseline();
        pairs[15] = pair(COST_P95_MAX_NS, 1);
        let verdict = cost(&pairs, 16 * 8_000_000, 0, 32);
        assert!(verdict.p95_cost_ok);
        assert!(verdict.pass);
    }

    #[test]
    fn cost_gate_refuses_an_unequal_sync_count() {
        let mut pairs = baseline();
        pairs[3] = pair(5_000_000, 2);
        let verdict = cost(&pairs, 16 * 10_000_000, 0, 32);
        assert!(!verdict.pass);
        assert!(!verdict.sync_uniform);
    }

    #[test]
    fn cost_gate_refuses_two_barriers_even_when_every_pair_uses_them() {
        let pairs = vec![pair(5_000_000, 2); 16];
        let verdict = cost(&pairs, 16 * 10_000_000, 0, 32);
        assert!(!verdict.pass);
        assert!(!verdict.sync_uniform);
    }

    #[test]
    fn cost_gate_refuses_more_than_seven_point_two_milliseconds_mean() {
        let pairs = baseline();
        // Exactly the 7.2 ms mean is admitted.
        let exact = cost(&pairs, 160_000_000, 70_400_000, 32);
        assert!(exact.mean_service_ok);
        assert_eq!(exact.mean_service_plus_rotation_ns, MEAN_SERVICE_MAX_NS);
        // One nanosecond more per ACK crosses the envelope.
        let over = cost(&pairs, 160_000_000, 70_400_032, 32);
        assert!(!over.pass);
        assert!(!over.mean_service_ok);
        assert!(over.mean_service_plus_rotation_ns > MEAN_SERVICE_MAX_NS);
    }

    #[test]
    fn queue_depth_counts_only_earlier_due_unacked_offers() {
        let windows = [
            AckWindow {
                due_ns: 0,
                ack_ns: 100,
            },
            AckWindow {
                due_ns: 8,
                ack_ns: 300,
            },
            AckWindow {
                due_ns: 16,
                ack_ns: 50,
            },
            AckWindow {
                due_ns: 200,
                ack_ns: 250,
            },
        ];
        assert_eq!(queue_depth(&windows, 200), 1);
        assert_eq!(queue_depth(&windows, 300), 0);
        assert_eq!(queue_depth(&windows, 101), 1);
        assert_eq!(queue_depth(&windows, 0), 0);
    }

    #[test]
    fn queue_depth_at_a_run_boundary_counts_the_due_prefix() {
        let period = 8u64;
        let windows: Vec<AckWindow> = (0..40u64)
            .map(|index| AckWindow {
                due_ns: index * period,
                ack_ns: if index < 32 {
                    index * period + 1
                } else {
                    10_000
                },
            })
            .collect();
        assert_eq!(queue_depth(&windows, 32 * period), 0);
        assert_eq!(queue_depth(&windows, 40 * period), 8);
    }
}
