use super::*;
use crate::AssessmentOutcome;

/// Statements from production, not commands to approve, deploy or roll back.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub schema: String,
    pub installation: String,
    pub release: String,
    pub source_sha256: String,
    pub at_unix_seconds: u64,
    pub evidence_sha256: String,
    pub action: Action,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Built {
        production_revision: String,
        binary_sha256: String,
    },
    Reviewed {
        outcome: AssessmentOutcome,
    },
    Approved,
    Deployed,
    RolledBack {
        to: String,
    },
    Regression {
        case: String,
    },
    Resolved {
        case: String,
    },
}

#[derive(Debug, Serialize)]
pub struct Release {
    pub source_name: String,
    pub source_sha256: String,
    pub production_revision: String,
    pub binary_sha256: String,
    pub build_evidence_sha256: String,
    pub review: Option<AssessmentOutcome>,
    pub approval_sha256: Option<String>,
    pub open_regressions: BTreeMap<String, String>,
    pub rolled_back: bool,
}

impl Release {
    fn invalidate(&mut self) {
        self.review = None;
        self.approval_sha256 = None;
    }

    fn approved(&self) -> bool {
        !self.rolled_back
            && self.open_regressions.is_empty()
            && self.approval_sha256.is_some()
            && self.review == Some(AssessmentOutcome::EligibleForReview)
    }
}

#[derive(Debug, Default, Serialize)]
pub struct State {
    pub installation: Option<String>,
    pub last_at: u64,
    pub releases: BTreeMap<String, Release>,
    pub active: Option<String>,
    pub predecessors: Vec<String>,
}

impl State {
    pub(super) fn apply(&mut self, e: &Event, name: &str) -> Result<()> {
        use Action::*;
        check(
            e.schema == "qoredb/production-event/v1",
            "wrong production event schema",
        )?;
        validate_token("installation", &e.installation)?;
        validate_token("release", &e.release)?;
        check(
            e.release != "offline" && e.at_unix_seconds > 0 && e.at_unix_seconds >= self.last_at,
            "reserved release name or reversed event time",
        )?;
        check(
            digest(&e.evidence_sha256) && e.source_sha256 != e.evidence_sha256,
            "bad production evidence pin",
        )?;
        check(
            self.installation
                .as_ref()
                .is_none_or(|id| id == &e.installation),
            "a production history is scoped to one installation",
        )?;
        self.installation = Some(e.installation.clone());
        self.last_at = e.at_unix_seconds;

        if let Built {
            production_revision,
            binary_sha256,
        } = &e.action
        {
            revision(production_revision)?;
            check(
                digest(binary_sha256)
                    && binary_sha256 != &e.evidence_sha256
                    && binary_sha256 != &e.source_sha256,
                "invalid build identity",
            )?;
            check(
                !self.releases.contains_key(&e.release),
                "a release ID cannot be rebuilt or rebound",
            )?;
            self.releases.insert(
                e.release.clone(),
                Release {
                    source_name: name.into(),
                    source_sha256: e.source_sha256.clone(),
                    production_revision: production_revision.clone(),
                    binary_sha256: binary_sha256.clone(),
                    build_evidence_sha256: e.evidence_sha256.clone(),
                    review: None,
                    approval_sha256: None,
                    open_regressions: BTreeMap::new(),
                    rolled_back: false,
                },
            );
            return Ok(());
        }
        let r = self
            .releases
            .get_mut(&e.release)
            .ok_or_else(|| GoalError::Invalid("no build for this release".into()))?;
        check(
            r.source_sha256 == e.source_sha256,
            "event refers to a different source",
        )?;
        match &e.action {
            Built { .. } => unreachable!(),
            Reviewed { outcome } => {
                check(
                    !r.rolled_back
                        && (r.open_regressions.is_empty()
                            || *outcome != AssessmentOutcome::EligibleForReview),
                    "cannot record positive review with outstanding regressions or after rollback",
                )?;
                r.review = Some(outcome.clone());
                r.approval_sha256 = None;
            }
            Approved => {
                check(
                    !r.rolled_back
                        && r.open_regressions.is_empty()
                        && r.review == Some(AssessmentOutcome::EligibleForReview)
                        && r.approval_sha256.is_none(),
                    "approval requires a current eligible review and no outstanding regression",
                )?;
                r.approval_sha256 = Some(e.evidence_sha256.clone());
            }
            Deployed => {
                check(
                    r.approved()
                        && self.active.as_ref() != Some(&e.release)
                        && !self.predecessors.contains(&e.release),
                    "deployment needs a new approved release; use rollback for a predecessor",
                )?;
                if let Some(old) = self.active.replace(e.release.clone()) {
                    self.predecessors.push(old);
                }
            }
            RolledBack { to } => {
                check(
                    self.active.as_ref() == Some(&e.release),
                    "only the active release can be rolled back",
                )?;
                r.invalidate();
                r.rolled_back = true;
                if to == "offline" {
                    self.active = None;
                    self.predecessors.clear();
                } else {
                    check(
                        self.predecessors.last() == Some(to)
                            && self.releases.get(to).is_some_and(Release::approved),
                        "rollback must restore the last approved predecessor or explicitly go offline",
                    )?;
                    self.active = self.predecessors.pop();
                }
            }
            Regression { case } => {
                validate_token("regression case", case)?;
                check(
                    r.open_regressions
                        .insert(case.clone(), e.evidence_sha256.clone())
                        .is_none(),
                    "case is already open",
                )?;
                r.invalidate();
            }
            Resolved { case } => {
                check(
                    r.open_regressions.remove(case).is_some(),
                    "no such open case",
                )?;
                // Resolution never reinstates prior approval.
                r.invalidate();
            }
        }
        Ok(())
    }
}
