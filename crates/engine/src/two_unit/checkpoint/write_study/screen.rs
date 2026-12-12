use serde::Serialize;

use super::Arm;
use super::driver::Trace;

const SCREEN_SCHEMA: &str = "qoredb-checkpoint-write-pressure-screen/v1";
const DECISION_SCHEMA: &str = "qoredb-checkpoint-write-pressure-decision/v1";
const LATENCY_P99_MAX_NS: u64 = 40_000_000;
pub(super) const JOURNAL_MEAN_MAX_BYTES: u64 = 64 * 1024;
const ROTATION_P95_MAX_NS: u64 = 16_000_000;
const PAIRS_REQUIRED: usize = 3;

#[derive(Serialize)]
struct ArmMetrics {
    arm: String,
    offers: u64,
    accepted: u64,
    refused: u64,
    p99_offer_to_ack_ns: Option<u64>,
    p99_commit_ns: Option<u64>,
    max_offer_to_ack_ns: Option<u64>,
    max_commit_ns: Option<u64>,
    max_start_lateness_ns: u64,
    journal_bytes_total: u64,
    journal_bytes_mean_per_ack: f64,
    journal_bytes_max: u64,
    journal_source: &'static str,
    rotations: u64,
    rotation_p95_ns: Option<u64>,
    rotation_max_ns: Option<u64>,
    offers_due_inside_rotation: u64,
    checkpoint_bytes_total: u64,
    checkpoint_bytes_max: Option<u64>,
    elapsed_ns: u64,
    newest_generation: Option<u64>,
    tip: Option<u64>,
    oldest_through: Option<u64>,
}

#[derive(Serialize)]
struct PairScreen {
    schema: &'static str,
    pair: usize,
    reference_all_acked: bool,
    latency_comparable: bool,
    candidate_all_acked: bool,
    candidate_latency_ok: bool,
    journal_ok: bool,
    rotation_ok: bool,
    inside_rotation_ok: bool,
    pair_ok: bool,
    reference: ArmMetrics,
    candidate: ArmMetrics,
}

#[derive(Serialize)]
struct Decision {
    schema: &'static str,
    full: bool,
    release: bool,
    decision_eligible: bool,
    pairs: usize,
    pairs_ok: usize,
    journal_misses: usize,
    rotation_misses: usize,
    candidate_latency_misses: usize,
    reference_budget_misses: usize,
    admission_misses: usize,
    actions: Vec<&'static str>,
    reason: String,
}

/// Reports the frozen latency and work screens. Correctness admission is the
/// parent's oracle; `pairs` must already contain correctness-admitted pairs.
pub(super) fn assess(pairs: &[(Trace, Trace)], full: bool) {
    let mut screens = Vec::with_capacity(pairs.len());
    for (index, pair) in pairs.iter().enumerate() {
        let (reference, candidate) = canonical_pair(pair, index);
        let screen = pair_screen(index, reference, candidate);
        println!(
            "write-pressure-screen {}",
            serde_json::to_string(&screen).expect("screen json")
        );
        screens.push(screen);
    }
    let decision = decide(&screens, full);
    println!(
        "write-pressure-decision {}",
        serde_json::to_string(&decision).expect("decision json")
    );
}

fn canonical_pair(pair: &(Trace, Trace), index: usize) -> (&Trace, &Trace) {
    let (first, second) = pair;
    match (is_reference(first), is_reference(second)) {
        (true, false) => (first, second),
        (false, true) => (second, first),
        _ => panic!("write-pressure pair {index} is not one reference and one candidate"),
    }
}

fn is_reference(trace: &Trace) -> bool {
    matches!(trace.arm, Arm::Reference)
}

fn pair_screen(index: usize, reference: &Trace, candidate: &Trace) -> PairScreen {
    let reference = metrics(reference);
    let candidate = metrics(candidate);
    let reference_all_acked = reference.accepted == reference.offers && reference.offers > 0;
    let latency_comparable = reference_all_acked
        && reference
            .p99_offer_to_ack_ns
            .is_some_and(|value| value <= LATENCY_P99_MAX_NS);
    let candidate_all_acked = candidate.accepted == candidate.offers && candidate.offers > 0;
    let candidate_latency_ok = latency_comparable
        && candidate_all_acked
        && match (candidate.p99_offer_to_ack_ns, reference.p99_offer_to_ack_ns) {
            (Some(candidate_p99), Some(reference_p99)) => {
                candidate_p99 <= LATENCY_P99_MAX_NS
                    && candidate_p99 <= reference_p99.saturating_mul(2)
            }
            _ => false,
        };
    let journal_ok = candidate.accepted > 0
        && candidate.journal_bytes_total
            <= candidate.accepted.saturating_mul(JOURNAL_MEAN_MAX_BYTES);
    let inside_rotation_ok =
        candidate.offers_due_inside_rotation.saturating_mul(4) <= candidate.offers;
    let rotation_ok = candidate
        .rotation_p95_ns
        .is_none_or(|value| value <= ROTATION_P95_MAX_NS)
        && inside_rotation_ok;
    PairScreen {
        schema: SCREEN_SCHEMA,
        pair: index + 1,
        reference_all_acked,
        latency_comparable,
        candidate_all_acked,
        candidate_latency_ok,
        journal_ok,
        rotation_ok,
        inside_rotation_ok,
        pair_ok: latency_comparable && candidate_latency_ok && journal_ok && rotation_ok,
        reference,
        candidate,
    }
}

fn metrics(trace: &Trace) -> ArmMetrics {
    let mut accepted = 0u64;
    let mut journal_total = 0u64;
    let mut journal_max = 0u64;
    let mut max_start_lateness = 0u64;
    let mut latency = Vec::new();
    let mut commit = Vec::new();
    for offer in &trace.offers {
        max_start_lateness = max_start_lateness.max(offer.start_ns.saturating_sub(offer.due_ns));
        if offer.receipt.is_some() {
            accepted += 1;
            latency.push(offer.ack_or_refused_ns.saturating_sub(offer.due_ns));
            commit.push(offer.ack_or_refused_ns.saturating_sub(offer.start_ns));
            journal_total = journal_total.saturating_add(offer.journal_bytes);
            journal_max = journal_max.max(offer.journal_bytes);
        }
    }
    let offers = trace.offers.len() as u64;
    let max_latency = latency.iter().copied().max();
    let max_commit = commit.iter().copied().max();
    let p99_offer_to_ack_ns = nearest_rank(&mut latency, 99);
    let p99_commit_ns = nearest_rank(&mut commit, 99);

    let mut rotation_durations: Vec<u64> = trace
        .rotations
        .iter()
        .map(|rotation| rotation.end_ns.saturating_sub(rotation.start_ns))
        .collect();
    let rotation_max_ns = rotation_durations.iter().copied().max();
    let rotation_p95_ns = nearest_rank(&mut rotation_durations, 95);
    let checkpoint_bytes_total = trace.rotations.iter().fold(0u64, |sum, rotation| {
        sum.saturating_add(rotation.checkpoint_bytes)
    });
    let checkpoint_bytes_max = trace
        .rotations
        .iter()
        .map(|rotation| rotation.checkpoint_bytes)
        .max();
    let offers_due_inside_rotation = trace
        .offers
        .iter()
        .filter(|offer| {
            trace
                .rotations
                .iter()
                .any(|rotation| rotation.start_ns <= offer.due_ns && offer.due_ns < rotation.end_ns)
        })
        .count() as u64;

    ArmMetrics {
        arm: trace.arm.name().to_string(),
        offers,
        accepted,
        refused: offers.saturating_sub(accepted),
        p99_offer_to_ack_ns,
        p99_commit_ns,
        max_offer_to_ack_ns: max_latency,
        max_commit_ns: max_commit,
        max_start_lateness_ns: max_start_lateness,
        journal_bytes_total: journal_total,
        journal_bytes_mean_per_ack: journal_total as f64 / accepted.max(1) as f64,
        journal_bytes_max: journal_max,
        journal_source: match trace.arm {
            Arm::Reference => "none",
            Arm::Checkpoint => "delta_file",
            Arm::Fused => "fused_lane",
        },
        rotations: trace.rotations.len() as u64,
        rotation_p95_ns,
        rotation_max_ns,
        offers_due_inside_rotation,
        checkpoint_bytes_total,
        checkpoint_bytes_max,
        elapsed_ns: trace.elapsed_ns,
        newest_generation: trace.newest_generation,
        tip: trace.tip,
        oldest_through: trace.oldest_through,
    }
}

fn nearest_rank(values: &mut [u64], per_hundred: u64) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    let count = values.len() as u64;
    let rank = per_hundred.saturating_mul(count).saturating_add(99) / 100;
    Some(values[rank.clamp(1, count) as usize - 1])
}

fn decide(screens: &[PairScreen], full: bool) -> Decision {
    let release = !cfg!(debug_assertions);
    let decision_eligible = full && release && screens.len() == PAIRS_REQUIRED;
    let pairs_ok = screens.iter().filter(|screen| screen.pair_ok).count();
    let journal_misses = screens.iter().filter(|screen| !screen.journal_ok).count();
    let rotation_misses = screens.iter().filter(|screen| !screen.rotation_ok).count();
    let reference_budget_misses = screens
        .iter()
        .filter(|screen| !screen.latency_comparable)
        .count();
    let candidate_latency_misses = screens
        .iter()
        .filter(|screen| {
            screen.latency_comparable && screen.candidate_all_acked && !screen.candidate_latency_ok
        })
        .count();
    let admission_misses = screens
        .iter()
        .filter(|screen| screen.reference.refused > 0 || screen.candidate.refused > 0)
        .count();

    let mut actions: Vec<&'static str> = Vec::new();
    let reason = if !full {
        actions.push("none");
        "smoke run: metrics computed; only a full release run may choose the next experiment"
            .to_string()
    } else if !release {
        actions.push("none");
        "not a release build: metrics computed; only a full release run may choose the next experiment"
            .to_string()
    } else if screens.len() != PAIRS_REQUIRED {
        actions.push("none");
        format!(
            "{} pairs observed; the frozen decision requires three paired runs",
            screens.len()
        )
    } else if pairs_ok == screens.len() {
        actions.push("small_multi_unit_test");
        "all three pairs met the latency, journal and rotation gates".to_string()
    } else {
        if journal_misses >= 2 {
            actions.push("smaller_decision_record");
        }
        if rotation_misses >= 2 {
            actions.push("incremental_checkpoint_test");
        }
        if actions.is_empty() {
            if candidate_latency_misses + admission_misses > 0 {
                actions.push("isolate_limiting_phase");
                format!(
                    "{candidate_latency_misses} candidate latency, {admission_misses} admission and {reference_budget_misses} reference-budget misses without a repeatable journal or rotation miss"
                )
            } else {
                actions.push("none");
                format!(
                    "no repeatable component miss; {pairs_ok}/{} pairs met every gate; {reference_budget_misses} reference-budget misses",
                    screens.len()
                )
            }
        } else {
            format!(
                "{journal_misses} journal and {rotation_misses} rotation misses; {candidate_latency_misses} candidate latency, {admission_misses} admission and {reference_budget_misses} reference-budget misses"
            )
        }
    };

    Decision {
        schema: DECISION_SCHEMA,
        full,
        release,
        decision_eligible,
        pairs: screens.len(),
        pairs_ok,
        journal_misses,
        rotation_misses,
        candidate_latency_misses,
        reference_budget_misses,
        admission_misses,
        actions,
        reason,
    }
}
