use serde::Serialize;

use super::Arm;
use super::driver::Trace;

const PAIR_SCHEMA: &str = "qoredb-checkpoint-write-phase-pair/v1";
const DECISION_SCHEMA: &str = "qoredb-checkpoint-write-phase-decision/v1";
const LATENCY_P99_MAX_NS: u64 = 40_000_000;
const PAIRS_REQUIRED: usize = 3;
const CONFIRMED_REQUIRED: usize = 2;
const ACTION: &str = "test_publication_barrier_reduction";

#[derive(Clone, Copy, Default, Serialize)]
struct Bucket {
    calls: u64,
    ns: u64,
}

macro_rules! accumulate {
    ($dst:expr, $src:expr) => {{
        $dst.calls = $dst.calls.saturating_add($src.calls);
        $dst.ns = $dst.ns.saturating_add($src.ns);
    }};
}

#[derive(Default)]
struct Totals {
    offers: u64,
    acked: u64,
    refused: u64,
    payload: Bucket,
    catalog_commit: Bucket,
    redo_encoding: Bucket,
    journal: Bucket,
    root: Bucket,
    residual_ns: u64,
    payload_file_sync: Bucket,
    payload_dir_sync: Bucket,
    journal_file_sync: Bucket,
    journal_dir_sync: Bucket,
    root_file_sync: Bucket,
    root_dir_sync: Bucket,
    service_ns: u64,
    offer_to_ack_p99_ns: Option<u64>,
    offer_to_ack_max_ns: Option<u64>,
}

fn totals(trace: &Trace) -> Totals {
    let mut totals = Totals::default();
    let mut offer_to_ack = Vec::new();
    for offer in &trace.offers {
        totals.offers = totals.offers.saturating_add(1);
        if offer.receipt.is_none() {
            totals.refused = totals.refused.saturating_add(1);
            continue;
        }
        totals.acked = totals.acked.saturating_add(1);
        let phases = &offer.phases;
        accumulate!(totals.payload, phases.payload);
        accumulate!(totals.catalog_commit, phases.catalog_commit);
        accumulate!(totals.redo_encoding, phases.redo_encoding);
        accumulate!(totals.journal, phases.journal);
        accumulate!(totals.root, phases.root);
        accumulate!(totals.payload_file_sync, phases.payload_file_sync);
        accumulate!(totals.payload_dir_sync, phases.payload_dir_sync);
        accumulate!(totals.journal_file_sync, phases.journal_file_sync);
        accumulate!(totals.journal_dir_sync, phases.journal_dir_sync);
        accumulate!(totals.root_file_sync, phases.root_file_sync);
        accumulate!(totals.root_dir_sync, phases.root_dir_sync);

        let service = offer.ack_or_refused_ns.saturating_sub(offer.start_ns);
        let intervals = phases
            .payload
            .ns
            .saturating_add(phases.catalog_commit.ns)
            .saturating_add(phases.redo_encoding.ns)
            .saturating_add(phases.journal.ns)
            .saturating_add(phases.root.ns);
        totals.residual_ns = totals
            .residual_ns
            .saturating_add(service.saturating_sub(intervals));
        totals.service_ns = totals.service_ns.saturating_add(service);
        offer_to_ack.push(offer.ack_or_refused_ns.saturating_sub(offer.due_ns));
    }
    totals.offer_to_ack_p99_ns = nearest_rank(&mut offer_to_ack, 99);
    totals.offer_to_ack_max_ns = offer_to_ack.iter().copied().max();
    totals
}

#[derive(Serialize)]
struct Ratio {
    numerator: u64,
    denominator: u64,
}

#[derive(Serialize)]
struct ArmReport {
    arm: &'static str,
    offers: u64,
    acked: u64,
    refused: u64,
    payload: Bucket,
    catalog_commit: Bucket,
    redo_encoding: Bucket,
    journal: Bucket,
    root: Bucket,
    residual_ns: u64,
    payload_file_sync: Bucket,
    payload_dir_sync: Bucket,
    journal_file_sync: Bucket,
    journal_dir_sync: Bucket,
    root_file_sync: Bucket,
    root_dir_sync: Bucket,
    commit_service_ns: u64,
    commit_service_mean: Option<Ratio>,
    offer_to_ack_p99_ns: Option<u64>,
    offer_to_ack_max_ns: Option<u64>,
}

impl Totals {
    fn report(self, arm: &'static str) -> ArmReport {
        let mean = (self.acked > 0).then_some(Ratio {
            numerator: self.service_ns,
            denominator: self.acked,
        });
        ArmReport {
            arm,
            offers: self.offers,
            acked: self.acked,
            refused: self.refused,
            payload: self.payload,
            catalog_commit: self.catalog_commit,
            redo_encoding: self.redo_encoding,
            journal: self.journal,
            root: self.root,
            residual_ns: self.residual_ns,
            payload_file_sync: self.payload_file_sync,
            payload_dir_sync: self.payload_dir_sync,
            journal_file_sync: self.journal_file_sync,
            journal_dir_sync: self.journal_dir_sync,
            root_file_sync: self.root_file_sync,
            root_dir_sync: self.root_dir_sync,
            commit_service_ns: self.service_ns,
            commit_service_mean: mean,
            offer_to_ack_p99_ns: self.offer_to_ack_p99_ns,
            offer_to_ack_max_ns: self.offer_to_ack_max_ns,
        }
    }
}

#[derive(Serialize)]
struct PairReport {
    schema: &'static str,
    pair: usize,
    time_unit: &'static str,
    time_scope: &'static str,
    sync_scope: &'static str,
    reference: ArmReport,
    candidate: ArmReport,
    both_arms_all_acked: bool,
    same_offer_count: bool,
    same_ack_count: bool,
    reference_p99_within_40ms: bool,
    candidate_p99_within_40ms: bool,
    candidate_p99_within_2x_reference: bool,
    candidate_latency_gate_missed: bool,
    service_excess_ns_numerator: i64,
    service_excess_ns_denominator: u64,
    service_excess_positive: bool,
    candidate_journal_root_sync_ns_numerator: u64,
    candidate_journal_root_sync_ns_denominator: u64,
    journal_root_sync_covers_half_service_excess: bool,
    confirmed: bool,
}

fn pair_report(index: usize, reference: &Trace, candidate: &Trace) -> PairReport {
    assert!(
        matches!(reference.arm, Arm::Reference),
        "pair {} first trace is not the reference arm",
        index + 1
    );
    assert!(
        matches!(candidate.arm, Arm::Checkpoint),
        "pair {} second trace is not the checkpoint arm",
        index + 1
    );
    let reference_totals = totals(reference);
    let candidate_totals = totals(candidate);
    let reference_p99 = reference_totals.offer_to_ack_p99_ns;
    let candidate_p99 = candidate_totals.offer_to_ack_p99_ns;
    let reference_acks = reference_totals.acked;
    let candidate_acks = candidate_totals.acked;

    let both_arms_all_acked = reference_totals.offers > 0
        && reference_totals.acked == reference_totals.offers
        && candidate_totals.acked == candidate_totals.offers;
    let same_offer_count = reference_totals.offers == candidate_totals.offers;
    let same_ack_count = reference_totals.acked == candidate_totals.acked;
    let reference_p99_within_40ms = reference_p99.is_some_and(|value| value <= LATENCY_P99_MAX_NS);
    let candidate_p99_within_40ms = candidate_p99.is_some_and(|value| value <= LATENCY_P99_MAX_NS);
    let candidate_p99_within_2x_reference = match (candidate_p99, reference_p99) {
        (Some(candidate), Some(reference)) => candidate <= reference.saturating_mul(2),
        _ => false,
    };
    let candidate_latency_gate_missed = candidate_p99.is_some()
        && !(candidate_p99_within_40ms && candidate_p99_within_2x_reference);

    let excess_numerator = service_excess_numerator(
        candidate_totals.service_ns,
        candidate_acks,
        reference_totals.service_ns,
        reference_acks,
    );
    let excess_denominator = service_excess_denominator(candidate_acks, reference_acks);
    let service_excess_positive = excess_numerator > 0;
    let candidate_sync_ns = candidate_totals
        .journal_file_sync
        .ns
        .saturating_add(candidate_totals.journal_dir_sync.ns)
        .saturating_add(candidate_totals.root_file_sync.ns)
        .saturating_add(candidate_totals.root_dir_sync.ns);
    let sync_covers_half = journal_root_sync_covers_half_service_excess(
        candidate_sync_ns,
        candidate_acks,
        excess_numerator,
        reference_acks,
    );
    let confirmed = both_arms_all_acked
        && same_offer_count
        && same_ack_count
        && reference_p99_within_40ms
        && candidate_latency_gate_missed
        && service_excess_positive
        && sync_covers_half;

    PairReport {
        schema: PAIR_SCHEMA,
        pair: index + 1,
        time_unit: "ns",
        time_scope: "integer wall nanoseconds summed over acknowledged offers",
        sync_scope: "nested inside payload, journal and root; not additional intervals",
        reference: reference_totals.report("reference"),
        candidate: candidate_totals.report("checkpoint"),
        both_arms_all_acked,
        same_offer_count,
        same_ack_count,
        reference_p99_within_40ms,
        candidate_p99_within_40ms,
        candidate_p99_within_2x_reference,
        candidate_latency_gate_missed,
        service_excess_ns_numerator: clamp_i64(excess_numerator),
        service_excess_ns_denominator: clamp_u64(excess_denominator),
        service_excess_positive,
        candidate_journal_root_sync_ns_numerator: candidate_sync_ns,
        candidate_journal_root_sync_ns_denominator: candidate_acks,
        journal_root_sync_covers_half_service_excess: sync_covers_half,
        confirmed,
    }
}

#[derive(Serialize)]
struct Decision {
    schema: &'static str,
    full_lossless: bool,
    release: bool,
    pairs: usize,
    required_pairs: usize,
    decision_eligible: bool,
    confirmed_pairs: usize,
    confirmed_pairs_required: usize,
    admission_or_count_mismatches: usize,
    reference_p99_misses: usize,
    candidate_latency_gate_misses: usize,
    service_excess_nonpositive_pairs: usize,
    journal_root_sync_gate_failures: usize,
    actions: Vec<&'static str>,
    reason: String,
}

/// Reports per-pair phase attribution and the frozen publication-wait rule.
/// The caller owns correctness admission and phase call/sum validation.
pub(super) fn assess(pairs: &[(Trace, Trace)], full_lossless: bool) {
    let mut reports = Vec::with_capacity(pairs.len());
    for (index, (reference, candidate)) in pairs.iter().enumerate() {
        let report = pair_report(index, reference, candidate);
        println!(
            "write-phase-pair {}",
            serde_json::to_string(&report).expect("write-phase pair json")
        );
        reports.push(report);
    }
    let decision = decide(&reports, full_lossless);
    println!(
        "write-phase-decision {}",
        serde_json::to_string(&decision).expect("write-phase decision json")
    );
}

fn decide(reports: &[PairReport], full_lossless: bool) -> Decision {
    let release = !cfg!(debug_assertions);
    let decision_eligible = full_lossless && release && reports.len() == PAIRS_REQUIRED;
    let confirmed_pairs = reports.iter().filter(|report| report.confirmed).count();
    let admission_or_count_mismatches = reports
        .iter()
        .filter(|report| {
            !(report.both_arms_all_acked && report.same_offer_count && report.same_ack_count)
        })
        .count();
    let reference_p99_misses = reports
        .iter()
        .filter(|report| !report.reference_p99_within_40ms)
        .count();
    let candidate_latency_gate_misses = reports
        .iter()
        .filter(|report| report.candidate_latency_gate_missed)
        .count();
    let service_excess_nonpositive_pairs = reports
        .iter()
        .filter(|report| !report.service_excess_positive)
        .count();
    let journal_root_sync_gate_failures = reports
        .iter()
        .filter(|report| !report.journal_root_sync_covers_half_service_excess)
        .count();

    let (actions, reason) = if !full_lossless {
        (
            vec!["none"],
            "not a full lossless run: attribution reported, but no supported publication hypothesis and no production changes; only a full release lossless run with three pairs may select the next experiment".to_string(),
        )
    } else if !release {
        (
            vec!["none"],
            "not a release build: attribution reported, but no supported publication hypothesis and no production changes; only a full release lossless run with three pairs may select the next experiment".to_string(),
        )
    } else if reports.len() != PAIRS_REQUIRED {
        (
            vec!["none"],
            format!(
                "{} pairs observed: no supported publication hypothesis and no production changes; the frozen decision requires three paired runs",
                reports.len()
            ),
        )
    } else if confirmed_pairs >= CONFIRMED_REQUIRED {
        (
            vec![ACTION],
            format!(
                "{confirmed_pairs}/{} pairs confirmed the publication-wait rule; select the publication-barrier experiment",
                reports.len()
            ),
        )
    } else {
        (
            vec!["none"],
            format!(
                "{confirmed_pairs}/{} pairs confirmed the publication-wait rule; no supported publication hypothesis and no production changes",
                reports.len()
            ),
        )
    };

    Decision {
        schema: DECISION_SCHEMA,
        full_lossless,
        release,
        pairs: reports.len(),
        required_pairs: PAIRS_REQUIRED,
        decision_eligible,
        confirmed_pairs,
        confirmed_pairs_required: CONFIRMED_REQUIRED,
        admission_or_count_mismatches,
        reference_p99_misses,
        candidate_latency_gate_misses,
        service_excess_nonpositive_pairs,
        journal_root_sync_gate_failures,
        actions,
        reason,
    }
}

fn service_excess_numerator(
    candidate_sum_ns: u64,
    candidate_acks: u64,
    reference_sum_ns: u64,
    reference_acks: u64,
) -> i128 {
    candidate_sum_ns as i128 * reference_acks as i128
        - reference_sum_ns as i128 * candidate_acks as i128
}

fn service_excess_denominator(candidate_acks: u64, reference_acks: u64) -> u128 {
    candidate_acks as u128 * reference_acks as u128
}

/// Mean service excess is `numerator / (candidate_acks * reference_acks)`.
/// Candidate mean journal+root sync is `sync_ns / candidate_acks`.
/// The gate `sync >= excess / 2` is therefore `2 * sync_ns * reference_acks >= numerator`.
fn journal_root_sync_covers_half_service_excess(
    sync_ns: u64,
    candidate_acks: u64,
    excess_numerator: i128,
    reference_acks: u64,
) -> bool {
    if excess_numerator <= 0 || candidate_acks == 0 || reference_acks == 0 {
        return false;
    }
    2u128
        .saturating_mul(sync_ns as u128)
        .saturating_mul(reference_acks as u128)
        >= excess_numerator as u128
}

fn clamp_i64(value: i128) -> i64 {
    i64::try_from(value).unwrap_or(if value < 0 { i64::MIN } else { i64::MAX })
}

fn clamp_u64(value: u128) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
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

#[cfg(test)]
mod tests {
    use super::{
        journal_root_sync_covers_half_service_excess, nearest_rank, service_excess_denominator,
        service_excess_numerator,
    };

    #[test]
    fn nearest_rank_uses_ceiling_rank() {
        assert_eq!(nearest_rank(&mut [], 99), None);
        assert_eq!(nearest_rank(&mut [7], 99), Some(7));
        let mut values: Vec<u64> = (1..=100).collect();
        assert_eq!(nearest_rank(&mut values, 99), Some(99));
        let mut values: Vec<u64> = (1..=130).collect();
        assert_eq!(nearest_rank(&mut values, 99), Some(129));
    }

    #[test]
    fn service_excess_is_an_exact_mean_difference() {
        assert_eq!(service_excess_numerator(200, 10, 100, 10), 1_000);
        assert_eq!(service_excess_denominator(10, 10), 100);
        assert_eq!(service_excess_numerator(100, 10, 100, 20), 1_000);
        assert_eq!(service_excess_denominator(10, 20), 200);
    }

    #[test]
    fn sync_gate_accepts_exactly_half_the_service_excess() {
        assert!(journal_root_sync_covers_half_service_excess(
            50, 10, 1_000, 10
        ));
        assert!(!journal_root_sync_covers_half_service_excess(
            49, 10, 1_000, 10
        ));
        assert!(journal_root_sync_covers_half_service_excess(
            25, 10, 1_000, 20
        ));
        assert!(!journal_root_sync_covers_half_service_excess(
            24, 10, 1_000, 20
        ));
        assert!(!journal_root_sync_covers_half_service_excess(
            1_000, 10, 0, 10
        ));
        assert!(!journal_root_sync_covers_half_service_excess(
            1_000, 0, 1_000, 10
        ));
    }
}
