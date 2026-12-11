use serde::{Deserialize, Serialize};

use crate::{
    CheckRule, Direction, GateCheck, GateSpec, GoalError, PromotionPolicy, RunMode,
    VERIFIED_CASE_FRACTION,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub gate: GateSpec,
    pub policy: PromotionPolicy,
}

impl Profile {
    pub fn validate_research(&self) -> Result<(), GoalError> {
        self.gate.validate()?;
        self.policy.validate().map_err(GoalError::Invalid)?;
        let mandatory: Vec<_> = self
            .gate
            .checks
            .iter()
            .filter(|check| check.mandatory)
            .map(|check| &check.rule)
            .collect();
        if !self.gate.domain.starts_with("research.")
            || !mandatory.contains(&&CheckRule::EvidenceStructure)
            || !mandatory.contains(&&CheckRule::AuditedRunner)
            || !mandatory.contains(&&CheckRule::LabelProvenance)
            || !mandatory.contains(&&CheckRule::OutcomeAccountingComplete)
            || !mandatory.iter().any(|rule| matches!(rule, CheckRule::SafetyChecksInclude { names } if names.iter().any(|name| name == "oracle_integrity")))
            || !self.policy.require_accepted_assessment
            || !self.policy.require_audited_runner
            || !self.policy.required_safety_checks.iter().any(|name| name == "oracle_integrity")
        {
            return Err(GoalError::Invalid(
                "custom profile must use research.* and require evidence structure, label provenance, audited runner, outcome accounting and oracle_integrity".into(),
            ));
        }
        Ok(())
    }
}

pub fn research_profile() -> Profile {
    let safety = vec!["oracle_integrity".into()];
    let checks = [
        (
            "evidence_structure",
            "Evidence shape and identity",
            CheckRule::EvidenceStructure,
        ),
        (
            "audited_runner",
            "Audited runner declaration",
            CheckRule::AuditedRunner,
        ),
        (
            "label_provenance",
            "Runner-produced holdout labels",
            CheckRule::LabelProvenance,
        ),
        (
            "outcome_accounting",
            "Independent outcomes and cost",
            CheckRule::OutcomeAccountingComplete,
        ),
        (
            "controlled_replay",
            "Paired cases were evaluated in a controlled replay",
            CheckRule::ModesInclude {
                modes: vec![RunMode::ControlledReplay],
            },
        ),
        (
            "oracle_integrity",
            "Fixed independent oracle and negative controls",
            CheckRule::SafetyChecksInclude {
                names: safety.clone(),
            },
        ),
    ]
    .into_iter()
    .map(|(id, title, rule)| GateCheck {
        id: id.into(),
        title: title.into(),
        mandatory: true,
        rule,
    })
    .collect();
    Profile {
        gate: GateSpec {
            domain: "research.controlled".into(),
            version: "v1".into(),
            checks,
        },
        policy: PromotionPolicy {
            holdout_metric: VERIFIED_CASE_FRACTION.into(),
            holdout_direction: Direction::Up,
            min_holdout_gain: 0.01,
            max_cost_increase_permille: 0,
            minimum_evidence_bytes: 0,
            require_non_screen: false,
            require_audited_runner: true,
            require_accepted_assessment: true,
            required_safety_checks: safety,
        },
    }
}
