use serde::{Deserialize, Serialize};

use super::Evidence;
use crate::GoalError;
use crate::canonical::{digest_of, is_sha256};
use crate::gate::CheckStatus;

/// One frozen verification plan; one installation and history per observation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Verification {
    pub plan_sha256: String,
    pub subject_sha256: String,
    pub reports: Vec<SuiteReport>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuiteReport {
    pub name: String,
    pub planned: u64,
    pub checked: u64,
    pub failed: u64,
    pub results_sha256: String,
}

impl Verification {
    /// Digest of the runner's scoped receipt, not an attestation.
    pub fn receipt_sha256(
        &self,
        evidence: &Evidence,
        report: &SuiteReport,
    ) -> Result<String, GoalError> {
        Ok(digest_of(&(
            "qoredb-goals/verification/v1",
            &evidence.run_id,
            &evidence.nomination_id,
            &evidence.task,
            &evidence.runner,
            &evidence.environment,
            &evidence.dataset,
            &evidence.boundary,
            &evidence.coverage,
            &self.plan_sha256,
            &self.subject_sha256,
            report,
        ))?)
    }

    fn plan(&self) -> (&str, Vec<(&str, u64)>) {
        let mut suites: Vec<_> = self
            .reports
            .iter()
            .map(|report| (report.name.as_str(), report.planned))
            .collect();
        suites.sort_unstable();
        (&self.plan_sha256, suites)
    }
}

impl Evidence {
    pub(crate) fn same_verification_plan(&self, other: &Self) -> bool {
        self.verification.as_ref().map(Verification::plan)
            == other.verification.as_ref().map(Verification::plan)
    }

    pub(crate) fn verified_suite(&self, name: &str) -> (CheckStatus, String) {
        use CheckStatus::{Eligible, Missing, Refuted};

        let Some(series) = &self.verification else {
            return (Missing, "no verifier reports".into());
        };
        let mut matches = series.reports.iter().filter(|r| r.name == name);
        let Some(report) = matches.next() else {
            return (Missing, format!("missing verifier suite {name}"));
        };
        if matches.next().is_some() {
            return (Refuted, format!("duplicate verifier suite {name}"));
        }
        if report.planned == 0 || report.checked > report.planned || report.failed > report.checked
        {
            return (Refuted, format!("invalid case counts for {name}"));
        }
        if report.failed != 0 {
            return (Refuted, format!("{} failed cases in {name}", report.failed));
        }
        let artifacts = &self.integrity.artifact_digests;
        for digest in [
            &series.plan_sha256,
            &series.subject_sha256,
            &report.results_sha256,
        ] {
            if !is_sha256(digest) || !artifacts.contains(digest) {
                return (Refuted, format!("invalid or unlisted artifact for {name}"));
            }
        }
        if !series
            .receipt_sha256(self, report)
            .is_ok_and(|digest| artifacts.contains(&digest))
        {
            return (
                Refuted,
                format!("{name} receipt does not bind to this run and subject"),
            );
        }
        let detail = format!(
            "{}/{} cases checked for {name}",
            report.checked, report.planned
        );
        if report.checked < report.planned {
            (Missing, detail)
        } else {
            (Eligible, detail)
        }
    }
}
