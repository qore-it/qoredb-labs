use super::super::compare::Verdict;
use super::harness::{Spec, compare_with, honest_pair};
use super::support::{Sample, check, mode_of};
use super::{MetricId, Mode, plan};

#[test]
fn a_noisy_self_comparison_keeps_its_failure_and_exposes_both_tails() {
    let (mut plan, _) = plan::load(None).unwrap();
    plan.repetitions = 9;
    plan.baseline_group_size = 8;
    let side = |p99: [u64; 9]| {
        Spec::steady(
            p99.into_iter()
                .map(|commit_p99| Sample {
                    commit_p99,
                    ..Sample::steady()
                })
                .collect(),
        )
    };
    let before = side([
        22068, 12388, 18545, 24721, 266147, 16549, 17945, 35032, 17735,
    ]);
    let after = side([
        177970, 19922, 78232, 73431, 16517, 26259, 22060, 16549, 21735,
    ]);
    let run = compare_with(&plan, before, after).unwrap();
    assert_eq!(run.outcome.status, "failed");
    let row = mode_of(&run.outcome.scenarios[0], Mode::Concurrent);
    let result = check(row, MetricId::CommitP99Us);
    assert_eq!(result.verdict, Verdict::Regressed);
    assert_eq!(
        (result.baseline_median, result.candidate_median),
        (Some(18545.), Some(22060.))
    );
    let pairs = result.pairing.as_ref().unwrap();
    assert_eq!(
        (pairs.min_delta, pairs.median_delta, pairs.max_delta),
        (-249630., 7534., 155902.)
    );
    assert_eq!(
        (
            pairs.baseline_first.regressed,
            pairs.baseline_first.improved
        ),
        (4, 1)
    );
    assert_eq!(
        (
            pairs.candidate_first.regressed,
            pairs.candidate_first.improved
        ),
        (3, 1)
    );
}

#[test]
fn paired_majority_cannot_excuse_a_failed_median() {
    let (plan, _) = plan::load(None).unwrap();
    let samples = |rates: [f64; 3]| rates.into_iter().map(Sample::with_rate).collect();
    let run = honest_pair(
        &plan,
        samples([100., 200., 300.]),
        samples([120., 240., 150.]),
    )
    .unwrap();
    let mode = mode_of(&run.outcome.scenarios[0], Mode::Concurrent);
    let throughput = check(mode, MetricId::CommittedTxnsPerS);
    let d = throughput.pairing.as_ref().unwrap();
    assert_eq!(d.median_delta, 20.);
    assert_eq!(d.baseline_first.improved + d.candidate_first.improved, 2);
    assert_eq!(throughput.verdict, Verdict::Regressed);
    assert_eq!(run.outcome.status, "failed");
    let time = check(mode, MetricId::CommitP95Us).pairing.as_ref().unwrap();
    assert_eq!(
        time.baseline_first.unchanged + time.candidate_first.unchanged,
        3
    );
}
