use std::path::Path;

use serde::Serialize;

use super::{Contrast, Mode, driver::Trace};
use crate::StoreInfo;
use crate::two_unit::checkpoint::write_study::{
    Arm, ROTATE_EVERY,
    verify::{self, AcknowledgedOffer, PublishedTip, Recovery},
};
use crate::two_unit::checkpoint::{MAX_DELTA_BYTES, MAX_RECORDS, disk::BUNDLE_HEADER_BYTES};

const ACK_P99_BUDGET_NS: u64 = 40_000_000;

#[derive(Serialize)]
pub(super) struct Summary {
    mode: Mode,
    offered: u64,
    acked: u64,
    refused: u64,
    single_publications: u64,
    paired_publications: u64,
    fused_publications: u64,
    fused_file_syncs: u64,
    fused_publication_ns: u64,
    fused_payload_copy_ns: u64,
    fused_pair_cost_p95_ns: Option<u64>,
    same_pair_sync_count: bool,
    root_file_syncs: u64,
    root_dir_syncs: u64,
    root_sync_ns: u64,
    journal_file_syncs: u64,
    journal_dir_syncs: u64,
    journal_sync_ns: u64,
    formation_ns: u64,
    max_formation_ns: u64,
    service_ns: u64,
    ack_p99_ns: u64,
    elapsed_ns: u64,
    rotation_ns: u64,
    rotation_p95_ns: u64,
}

impl Summary {
    pub(super) fn acked(&self) -> u64 {
        self.acked
    }

    pub(super) fn refused(&self) -> u64 {
        self.refused
    }

    pub(super) fn service_ns(&self) -> u64 {
        self.service_ns
    }

    pub(super) fn ack_p99_ns(&self) -> u64 {
        self.ack_p99_ns
    }

    pub(super) fn rotation_ns(&self) -> u64 {
        self.rotation_ns
    }

    pub(super) fn same_pair_sync_count(&self) -> bool {
        self.same_pair_sync_count
    }
}

pub(super) fn verify(
    root: &Path,
    seeded: StoreInfo,
    offered: u64,
    trace: &Trace,
) -> (Summary, Recovery) {
    assert_eq!(trace.offered, offered);
    let fused = trace.mode == Mode::Fused;
    let arm = if fused { Arm::Fused } else { Arm::Checkpoint };
    let mut index = 0;
    let mut previous_end = 0;
    let mut oldest = 0;
    let mut newest = 0;
    let mut rotations = trace.rotations.iter();
    let mut accepted = Vec::new();
    let mut latencies = Vec::new();
    let mut rotation_times = Vec::new();
    let mut pair_costs = Vec::new();
    let mut pair_syncs = Vec::new();
    let mut summary = Summary {
        mode: trace.mode,
        offered,
        acked: 0,
        refused: 0,
        single_publications: 0,
        paired_publications: 0,
        fused_publications: 0,
        fused_file_syncs: 0,
        fused_publication_ns: 0,
        fused_payload_copy_ns: 0,
        fused_pair_cost_p95_ns: None,
        same_pair_sync_count: false,
        root_file_syncs: 0,
        root_dir_syncs: 0,
        root_sync_ns: 0,
        journal_file_syncs: 0,
        journal_dir_syncs: 0,
        journal_sync_ns: 0,
        formation_ns: 0,
        max_formation_ns: 0,
        service_ns: 0,
        ack_p99_ns: 0,
        elapsed_ns: trace.elapsed_ns,
        rotation_ns: 0,
        rotation_p95_ns: 0,
    };
    for publication in &trace.publications {
        assert_eq!(publication.index, index);
        assert!(publication.ready_ns >= index * trace.period_ns);
        assert!(publication.ready_ns >= previous_end);
        let until_rotation = ROTATE_EVERY - summary.acked % ROTATE_EVERY;
        let room = MAX_RECORDS - (summary.acked - oldest);
        let (size, requested) = if trace.mode.pairs() && until_rotation >= 2 && room >= 2 {
            let second_due = (index + 1) * trace.period_ns;
            if index + 1 < offered && second_due <= publication.ready_ns + trace.period_ns {
                (2, second_due.saturating_sub(publication.ready_ns))
            } else {
                (1, trace.period_ns)
            }
        } else {
            (1, 0)
        };
        assert_eq!(publication.size, size);
        assert_eq!(publication.wait_requested_ns, requested);
        assert!(index + size <= offered);
        assert!(publication.start_ns >= publication.ready_ns + requested);
        assert!(publication.start_ns >= (index + size - 1) * trace.period_ns);
        assert!(publication.end_ns >= publication.start_ns);
        assert!(publication.end_ns >= (index + size - 1) * trace.period_ns);
        assert_eq!(publication.receipts.len(), publication.journal_bytes.len());
        let acked = publication.receipts.len() as u64;
        assert!(match publication.refusal {
            Some(_) => acked == 0,
            None => acked == size && size <= room,
        });
        let service_ns = publication.end_ns - publication.start_ns;
        let bundled = trace.mode == Mode::Bundle && size == 2;
        if fused {
            verify::check_fused_phases(publication.phases, service_ns, acked);
            if acked != 0 {
                pair_costs.push(
                    publication
                        .phases
                        .fused_publication
                        .ns
                        .saturating_add(publication.phases.fused_payload_copy.ns),
                );
                pair_syncs.push(fused_barriers(publication.phases));
            }
        } else {
            verify::check_phase_objects(
                Arm::Checkpoint,
                publication.phases,
                service_ns,
                acked,
                if bundled { acked.min(1) } else { acked },
            );
        }
        let formation_ns = publication.start_ns - publication.ready_ns;
        summary.formation_ns += formation_ns;
        summary.max_formation_ns = summary.max_formation_ns.max(formation_ns);
        if acked != 0 {
            summary.single_publications += u64::from(size == 1);
            summary.paired_publications += u64::from(size == 2);
            summary.service_ns += service_ns;
            summary.fused_publications += u64::from(fused);
            summary.fused_file_syncs += publication.phases.fused_file_sync.calls;
            summary.fused_publication_ns += publication.phases.fused_publication.ns;
            summary.fused_payload_copy_ns += publication.phases.fused_payload_copy.ns;
            summary.root_file_syncs += publication.phases.root_file_sync.calls;
            summary.root_dir_syncs += publication.phases.root_dir_sync.calls;
            summary.root_sync_ns +=
                publication.phases.root_file_sync.ns + publication.phases.root_dir_sync.ns;
            summary.journal_file_syncs += publication.phases.journal_file_sync.calls;
            summary.journal_dir_syncs += publication.phases.journal_dir_sync.calls;
            summary.journal_sync_ns +=
                publication.phases.journal_file_sync.ns + publication.phases.journal_dir_sync.ns;
        }
        for (member, (&receipt, &journal_bytes)) in publication
            .receipts
            .iter()
            .zip(&publication.journal_bytes)
            .enumerate()
        {
            if fused {
                assert!(
                    journal_bytes > 0,
                    "fused member {member} has no durable body charge"
                );
            } else {
                let overhead = if bundled { BUNDLE_HEADER_BYTES } else { 0 };
                assert!(
                    (1 + overhead..=MAX_DELTA_BYTES as u64 + overhead).contains(&journal_bytes)
                );
            }
            let offer = index + member as u64;
            latencies.push(publication.end_ns - offer * trace.period_ns);
            accepted.push(AcknowledgedOffer {
                index: offer,
                receipt,
                journal_bytes,
            });
        }
        summary.acked += acked;
        summary.refused += size - acked;
        previous_end = publication.end_ns;
        index += size;
        if acked != 0 && summary.acked.is_multiple_of(ROTATE_EVERY) {
            let rotation = rotations
                .next()
                .expect("checkpoint at the rotation boundary");
            assert_eq!(rotation.after_offer, index - 1);
            assert!(rotation.start_ns >= publication.end_ns);
            assert!(rotation.end_ns >= rotation.start_ns && rotation.checkpoint_bytes > 0);
            previous_end = rotation.end_ns;
            oldest = newest;
            newest = summary.acked;
            rotation_times.push(rotation.end_ns - rotation.start_ns);
        }
    }
    assert_eq!(index, offered);
    assert!(rotations.next().is_none() && trace.elapsed_ns >= previous_end);
    assert_eq!(trace.oldest_through, oldest);
    assert_eq!(trace.tip, summary.acked);
    if fused {
        assert_eq!(summary.root_file_syncs, 0);
        assert_eq!(summary.root_dir_syncs, 0);
        assert_eq!(summary.journal_file_syncs, 0);
        assert_eq!(summary.journal_dir_syncs, 0);
        assert_eq!(
            summary.fused_publications,
            summary.single_publications + summary.paired_publications
        );
        assert_eq!(summary.fused_file_syncs, summary.fused_publications);
        summary.same_pair_sync_count =
            !pair_syncs.is_empty() && pair_syncs.windows(2).all(|pair| pair[0] == pair[1]);
        summary.fused_pair_cost_p95_ns = nearest_rank(&mut pair_costs, 95);
    } else {
        assert_eq!(
            summary.root_file_syncs,
            summary.single_publications + summary.paired_publications
        );
        assert_eq!(summary.root_dir_syncs, summary.root_file_syncs);
        let journal_objects = if trace.mode == Mode::Bundle {
            summary.single_publications + summary.paired_publications
        } else {
            summary.acked
        };
        assert_eq!(summary.journal_file_syncs, journal_objects);
        assert_eq!(summary.journal_dir_syncs, journal_objects);
    }
    assert_eq!(trace.newest_generation, summary.acked / ROTATE_EVERY + 1);
    summary.ack_p99_ns = nearest_rank(&mut latencies, 99).expect("trace has acknowledged offers");
    summary.rotation_ns = rotation_times.iter().sum();
    summary.rotation_p95_ns = nearest_rank(&mut rotation_times, 95).unwrap_or(0);

    let recovery = verify::recover_acknowledgements(
        root,
        seeded,
        arm,
        &accepted,
        Some(PublishedTip {
            newest_generation: trace.newest_generation,
            index: trace.tip,
            oldest_through: trace.oldest_through,
        }),
    );
    (summary, recovery)
}

fn fused_barriers(phases: crate::ack_trace::AckPhases) -> u64 {
    phases.fused_file_sync.calls
        + phases.payload_file_sync.calls
        + phases.payload_dir_sync.calls
        + phases.journal_file_sync.calls
        + phases.journal_dir_sync.calls
        + phases.root_file_sync.calls
        + phases.root_dir_sync.calls
}

pub(super) fn nearest_rank(values: &mut [u64], percentile: usize) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    Some(values[(percentile * values.len()).div_ceil(100) - 1])
}

#[derive(Serialize)]
pub(super) struct Finding {
    pair: usize,
    comparable: bool,
    helpful: bool,
    within_ack_budget: bool,
}

pub(super) fn compare(
    contrast: Contrast,
    pair: usize,
    control: &Summary,
    candidate: &Summary,
) -> Finding {
    assert_eq!([control.mode, candidate.mode], contrast.modes());
    let comparable =
        control.offered == candidate.offered && control.refused == 0 && candidate.refused == 0;
    let finding = Finding {
        pair,
        comparable,
        helpful: comparable
            && u128::from(candidate.service_ns) * 10 <= u128::from(control.service_ns) * 9
            && candidate.ack_p99_ns <= control.ack_p99_ns,
        within_ack_budget: comparable && candidate.ack_p99_ns <= ACK_P99_BUDGET_NS,
    };
    let report = match contrast {
        Contrast::Root => serde_json::json!({
            "finding": finding, "single": control, "grouped": candidate,
        }),
        Contrast::Journal => serde_json::json!({
            "finding": finding, "separate": control, "bundled": candidate,
        }),
    };
    println!("{}-screen {report}", contrast.tag(),);
    finding
}

pub(super) fn decide(contrast: Contrast, findings: &[Finding], full: bool) {
    let qualified = full && findings.len() == 3 && !cfg!(debug_assertions);
    let comparable = findings.iter().filter(|row| row.comparable).count();
    let helpful = findings.iter().filter(|row| row.helpful).count();
    let within_ack_budget = findings.iter().filter(|row| row.within_ack_budget).count();
    let action = if !qualified {
        "none"
    } else if helpful < 2 {
        "inspect_service_and_formation"
    } else if within_ack_budget < 3 {
        match contrast {
            Contrast::Root => "test_journal_barrier_separately",
            Contrast::Journal => "attribute_remaining_waits",
        }
    } else {
        "check_original_reference_gate"
    };
    println!(
        "{}-decision {}",
        contrast.tag(),
        serde_json::json!({
            "schema": format!("qoredb/{}-decision/v1", contrast.tag()),
            "full": full,
            "decision_eligible": qualified,
            "pairs": findings.len(),
            "comparable": comparable,
            "helpful": helpful,
            "within_ack_budget": within_ack_budget,
            "action": action,
            "qualification_evidence": false,
        })
    );
}
