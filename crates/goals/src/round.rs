//! Round orchestration. A round compares a fresh incumbent re-run with a
//! challenger on one fresh holdout, then appends an audited record. The archive
//! allocates durable ids; promotion is derived from the appended decision.

use crate::GoalError;
use crate::archive::{Archive, RoundDraft, RoundRun, SeedRun};
use crate::canonical::digest_of;
use crate::compare::{ComparisonReport, Decision, PromotionPolicy, RoundContext, compare, decide};
use crate::evidence::Evidence;
use crate::gate::{Assessment, GateSpec, evaluate};
use crate::model::{Nomination, validate_token};

#[derive(Debug, Clone, PartialEq)]
pub struct RoundEvaluation {
    pub incumbent_assessment: Assessment,
    pub challenger_assessment: Assessment,
    pub comparison: ComparisonReport,
    pub decision: Decision,
}

/// Pure evaluation with no archive mutation.
pub fn evaluate_round(
    gate: &GateSpec,
    policy: &PromotionPolicy,
    nomination: &Nomination,
    incumbent: &Evidence,
    challenger: &Evidence,
    context: &RoundContext,
) -> Result<RoundEvaluation, GoalError> {
    nomination.validate()?;
    policy.validate().map_err(GoalError::Invalid)?;
    let incumbent_assessment = evaluate(gate, incumbent)?;
    let challenger_assessment = evaluate(gate, challenger)?;
    let comparison = compare(
        nomination,
        incumbent,
        challenger,
        &incumbent_assessment,
        &challenger_assessment,
        context,
        policy,
    );
    let decision = decide(&comparison);
    Ok(RoundEvaluation {
        incumbent_assessment,
        challenger_assessment,
        comparison,
        decision,
    })
}

pub fn seed(
    archive: &mut Archive,
    gate: &GateSpec,
    evidence: Evidence,
) -> Result<SeedRun, GoalError> {
    let assessment = evaluate(gate, &evidence)?;
    archive.append_seed(evidence, assessment)
}

/// Refuse gate, policy or evidence-profile drift from the archived champion,
/// then evaluate and append. A rejected comparison stays archived and does not
/// move the champion.
pub fn run_round(
    archive: &mut Archive,
    gate: &GateSpec,
    policy: &PromotionPolicy,
    nomination: Nomination,
    incumbent: Evidence,
    challenger: Evidence,
) -> Result<RoundRun, GoalError> {
    nomination.validate()?;
    validate_token("nomination id", &nomination.id)?;
    nomination.task.validate()?;
    policy.validate().map_err(GoalError::Invalid)?;

    let Some(champion) = archive.champion_view(&nomination.task)? else {
        return Err(GoalError::NotFound(format!(
            "task {} has no champion; seed it first",
            nomination.task.slug()
        )));
    };
    if incumbent.task != nomination.task || challenger.task != nomination.task {
        return Err(GoalError::Invalid(
            "both observations must use the nomination's task and failure family".into(),
        ));
    }
    if incumbent.nomination_id != champion.nomination_id {
        return Err(GoalError::Invalid(format!(
            "incumbent observation does not re-run the archived champion {} (expected nomination {:?})",
            champion.run_id, champion.nomination_id
        )));
    }
    if incumbent.environment.profile != champion.evidence.environment.profile {
        return Err(GoalError::Invalid(format!(
            "profile drift: champion profile {}, incumbent profile {}",
            champion.evidence.environment.profile, incumbent.environment.profile
        )));
    }
    let gate_id = gate.id();
    let gate_digest = digest_of(gate)?;
    if champion.gate_id != gate_id || champion.gate_digest != gate_digest {
        return Err(GoalError::Invalid(format!(
            "gate identity drift: champion {}, current {gate_id}",
            champion.gate_id
        )));
    }
    let policy_digest = digest_of(policy)?;
    if let Some(previous) = archive.policy_pin(&nomination.task)?
        && previous != policy_digest
    {
        return Err(GoalError::Invalid(
            "policy identity drifted from the first comparable evaluation".into(),
        ));
    }

    let context = archive.context(&nomination.task)?;
    let evaluation = evaluate_round(gate, policy, &nomination, &incumbent, &challenger, &context)?;
    archive.append_round(RoundDraft {
        task: nomination.task.clone(),
        gate_id,
        gate_digest,
        policy_digest,
        nomination,
        incumbent,
        challenger,
        incumbent_assessment: evaluation.incumbent_assessment,
        challenger_assessment: evaluation.challenger_assessment,
        comparison: evaluation.comparison,
        decision: evaluation.decision,
    })
}
