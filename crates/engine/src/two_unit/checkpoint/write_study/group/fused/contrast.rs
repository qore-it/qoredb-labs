use std::path::Path;

use serde::Serialize;

use super::super::super::verify::Recovery;
use super::super::super::{Arm, PERIOD_NS, ROTATE_EVERY, prepare};
use super::super::{
    driver::Trace,
    report::{self, Summary},
};
use super::gate::{self, AckWindow};
use super::{PAIRS_REQUIRED, crash_run};
use crate::StoreInfo;
use crate::two_unit::checkpoint::MAX_RECORDS;

const EVIDENCE_SCHEMA: &str = "qoredb/checkpoint-fused-pressure-evidence/v1";
const SCREEN_SCHEMA: &str = "qoredb/checkpoint-fused-pressure-screen/v1";
const DECISION_SCHEMA: &str = "qoredb/checkpoint-fused-pressure-decision/v1";
const ACK_P99_MAX_NS: u64 = 40_000_000;
const MAX_OUTSTANDING_AT_BOUNDARY: u64 = 2;
const QUEUE_BOUNDARIES: [u64; 4] = [32, 64, 96, 128];

type Observed<'a> = (&'a Trace, &'a Summary, &'a Recovery);

#[derive(Serialize)]
struct Screen {
    schema: &'static str,
    pair: usize,
    full: bool,
    offers: u64,
    bundle_acked: u64,
    fused_acked: u64,
    bundle_verified: u64,
    fused_verified: u64,
    bundle_ack_p99_ns: u64,
    fused_ack_p99_ns: u64,
    all_offers_acked: bool,
    verified_counts_match: bool,
    no_early_ack: bool,
    p99_within_budget: bool,
    bundle_p99_within_budget: bool,
    queue_depths: [u64; 4],
    bundle_queue_depths: [u64; 4],
    queue_ok: bool,
    rotation_cadence: bool,
    recovery_tail_ok: bool,
    sync_count_uniform: bool,
    singleton_seen: bool,
    pair_ok: bool,
}

#[derive(Serialize)]
struct Decision {
    schema: &'static str,
    phase: &'static str,
    full: bool,
    release: bool,
    decision_eligible: bool,
    pairs: usize,
    pairs_ok: usize,
    pass: bool,
    blocked: bool,
    qualification_evidence: bool,
    p99_misses: usize,
    queue_misses: usize,
    rotation_misses: usize,
    sync_misses: usize,
    admission_or_verify_misses: usize,
    actions: Vec<&'static str>,
    reason: String,
}

pub(super) fn run(
    seed_root: &Path,
    seeded: StoreInfo,
    tmp: &Path,
    cold: u64,
    offers: u64,
    full: bool,
) {
    let repeats = if full { PAIRS_REQUIRED } else { 1 };
    let mut screens = Vec::with_capacity(repeats);
    for repeat in 0..repeats {
        let bundle_root = tmp.join(format!("bundle-{repeat}"));
        let fused_root = tmp.join(format!("fused-{repeat}"));
        prepare(Arm::Checkpoint, seed_root, &bundle_root, seeded);
        prepare(Arm::Fused, seed_root, &fused_root, seeded);

        let order = if repeat % 2 == 0 { [0usize, 1] } else { [1, 0] };
        let roots = [
            (bundle_root.as_path(), "bundle"),
            (fused_root.as_path(), "fused"),
        ];
        let first = crash_run(roots[order[0]].1, roots[order[0]].0, offers);
        let second = crash_run(roots[order[1]].1, roots[order[1]].0, offers);
        let (bundle, fused) = if order[0] == 0 {
            (first, second)
        } else {
            (second, first)
        };

        let (bundle_summary, bundle_recovery) =
            report::verify(&bundle_root, seeded, offers, &bundle);
        let (fused_summary, fused_recovery) = report::verify(&fused_root, seeded, offers, &fused);
        println!(
            "fused-pressure-evidence {}",
            serde_json::json!({
                "schema": EVIDENCE_SCHEMA,
                "pair": repeat + 1,
                "first": roots[order[0]].1,
                "full": full,
                "cold_transactions": cold,
                "bundle": { "trace": &bundle, "recovery": &bundle_recovery },
                "fused": { "trace": &fused, "recovery": &fused_recovery },
            })
        );

        let screen = screen(
            repeat + 1,
            full,
            offers,
            (&bundle, &bundle_summary, &bundle_recovery),
            (&fused, &fused_summary, &fused_recovery),
        );
        println!(
            "fused-pressure-screen {}",
            serde_json::to_string(&screen).unwrap()
        );
        screens.push(screen);
    }
    let decision = decide(&screens, full);
    println!(
        "fused-pressure-decision {}",
        serde_json::to_string(&decision).unwrap()
    );
}

fn screen(
    pair: usize,
    full: bool,
    offers: u64,
    bundle: Observed<'_>,
    fused: Observed<'_>,
) -> Screen {
    let (bundle, bundle_summary, bundle_recovery) = bundle;
    let (fused, fused_summary, fused_recovery) = fused;
    let all_offers_acked = bundle_summary.acked() == offers
        && fused_summary.acked() == offers
        && bundle_summary.refused() == 0
        && fused_summary.refused() == 0;
    let verified_counts_match =
        bundle_recovery.verified_acks == offers && fused_recovery.verified_acks == offers;
    let no_early_ack = no_early_ack(bundle) && no_early_ack(fused);
    let p99_within_budget = fused_summary.ack_p99_ns() <= ACK_P99_MAX_NS;
    let bundle_p99_within_budget = bundle_summary.ack_p99_ns() <= ACK_P99_MAX_NS;
    let queue_depths = boundary_depths(fused);
    let bundle_queue_depths = boundary_depths(bundle);
    let queue_ok = queue_depths
        .iter()
        .all(|&depth| depth <= MAX_OUTSTANDING_AT_BOUNDARY);
    let rotation_cadence = rotation_cadence(bundle) && rotation_cadence(fused);
    let recovery_tail_ok = recovery_tail(bundle_recovery) && recovery_tail(fused_recovery);
    let sync_count_uniform = fused_summary.same_pair_sync_count();
    let singleton_seen = fused
        .publications
        .iter()
        .any(|publication| publication.size == 1);
    let safety = all_offers_acked
        && verified_counts_match
        && no_early_ack
        && rotation_cadence
        && recovery_tail_ok
        && sync_count_uniform
        && (full || singleton_seen);
    let timing = p99_within_budget && queue_ok;
    Screen {
        schema: SCREEN_SCHEMA,
        pair,
        full,
        offers,
        bundle_acked: bundle_summary.acked(),
        fused_acked: fused_summary.acked(),
        bundle_verified: bundle_recovery.verified_acks,
        fused_verified: fused_recovery.verified_acks,
        bundle_ack_p99_ns: bundle_summary.ack_p99_ns(),
        fused_ack_p99_ns: fused_summary.ack_p99_ns(),
        all_offers_acked,
        verified_counts_match,
        no_early_ack,
        p99_within_budget,
        bundle_p99_within_budget,
        queue_depths,
        bundle_queue_depths,
        queue_ok,
        rotation_cadence,
        recovery_tail_ok,
        sync_count_uniform,
        singleton_seen,
        pair_ok: if full { safety && timing } else { safety },
    }
}

fn boundary_depths(trace: &Trace) -> [u64; 4] {
    let windows: Vec<AckWindow> = trace
        .publications
        .iter()
        .flat_map(|publication| {
            (0..publication.receipts.len() as u64).map(move |member| {
                let index = publication.index + member;
                AckWindow {
                    due_ns: index.saturating_mul(trace.period_ns),
                    ack_ns: publication.end_ns,
                }
            })
        })
        .collect();
    QUEUE_BOUNDARIES.map(|boundary| gate::queue_depth(&windows, boundary * PERIOD_NS))
}

fn no_early_ack(trace: &Trace) -> bool {
    trace.publications.iter().all(|publication| {
        publication.end_ns
            >= (publication.index + publication.size - 1).saturating_mul(trace.period_ns)
    })
}

fn rotation_cadence(trace: &Trace) -> bool {
    let expected = trace.tip / ROTATE_EVERY;
    trace.rotations.len() as u64 == expected
        && trace
            .rotations
            .iter()
            .enumerate()
            .all(|(index, rotation)| rotation.after_offer == (index as u64 + 1) * ROTATE_EVERY - 1)
}

fn recovery_tail(recovery: &Recovery) -> bool {
    recovery
        .replay_records
        .is_some_and(|records| records <= MAX_RECORDS)
}

fn decide(screens: &[Screen], full: bool) -> Decision {
    let release = !cfg!(debug_assertions);
    let decision_eligible = full && release && screens.len() == PAIRS_REQUIRED;
    let pairs_ok = screens.iter().filter(|screen| screen.pair_ok).count();
    let p99_misses = screens
        .iter()
        .filter(|screen| !screen.p99_within_budget)
        .count();
    let queue_misses = screens.iter().filter(|screen| !screen.queue_ok).count();
    let rotation_misses = screens
        .iter()
        .filter(|screen| !screen.rotation_cadence || !screen.recovery_tail_ok)
        .count();
    let sync_misses = screens
        .iter()
        .filter(|screen| !screen.sync_count_uniform)
        .count();
    let admission_or_verify_misses = screens
        .iter()
        .filter(|screen| {
            !screen.all_offers_acked || !screen.verified_counts_match || !screen.no_early_ack
        })
        .count();
    let pass = decision_eligible && screens.iter().all(|screen| screen.pair_ok);
    let (actions, reason) = if !full {
        (
            vec!["none"],
            "smoke run: frozen crash, recovery and phase safety checked; no time-gate assertion"
                .to_string(),
        )
    } else if !release {
        (
            vec!["none"],
            "release build required for the fused pressure decision".to_string(),
        )
    } else if screens.len() != PAIRS_REQUIRED {
        (
            vec!["none"],
            format!(
                "{} paired runs observed; the frozen contrast requires three",
                screens.len()
            ),
        )
    } else if pass {
        (
            vec!["architecture_screen_passed"],
            "every candidate arm kept the offer, verification, queue and rotation gates; this screens the architecture and does not qualify production capacity".to_string(),
        )
    } else {
        let mut actions = vec!["test_ordered_overlap"];
        if queue_misses > 0 {
            actions.push("blocked_by_queue");
        }
        if p99_misses > 0 {
            actions.push("blocked_by_latency");
        }
        if rotation_misses > 0 {
            actions.push("blocked_by_rotation");
        }
        if sync_misses > 0 {
            actions.push("blocked_by_sync_count");
        }
        if admission_or_verify_misses > 0 {
            actions.push("blocked_by_admission_or_verification");
        }
        (
            actions,
            format!(
                "{pairs_ok}/{} pairs passed; p99={p99_misses} queue={queue_misses} rotation={rotation_misses} sync={sync_misses} admission_or_verify={admission_or_verify_misses} misses",
                screens.len()
            ),
        )
    };
    Decision {
        schema: DECISION_SCHEMA,
        phase: "paced_contrast",
        full,
        release,
        decision_eligible,
        pairs: screens.len(),
        pairs_ok,
        pass,
        blocked: !pass,
        qualification_evidence: false,
        p99_misses,
        queue_misses,
        rotation_misses,
        sync_misses,
        admission_or_verify_misses,
        actions,
        reason,
    }
}
