use super::*;

#[derive(Serialize, Debug)]
pub struct Candidate {
    pub manifest_sha256: String,
    pub binary_sha256: String,
    pub plan_sha256: String,
    pub store_passed: bool,
    pub performance_passed: bool,
}

#[derive(Serialize, Debug)]
pub struct Review {
    pub outcome: AssessmentOutcome,
    pub blockers: Vec<String>,
    pub assessment: Option<Assessment>,
    pub missing_logical_bytes: u64,
}

use crate::AssessmentOutcome;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Results {
    schema: String,
    name: String,
    run_id: String,
    subject_sha256: String,
    plan_sha256: String,
    setup_sha256: String,
    dataset_sha256: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    passed: bool,
    observation: String,
}

impl Candidate {
    fn bind(
        &self,
        plan: &Plan,
        drill: &Drill,
        e: &Evidence,
        mut read: impl FnMut(&str) -> Result<Vec<u8>>,
    ) -> Result<()> {
        let l = plan.limits.as_ref().ok_or_else(|| {
            GoalError::Invalid(
                "stage a plan with frozen operating limits before submitting field evidence".into(),
            )
        })?;
        require(
            e.task == TaskKey::new(DOMAIN, "release")
                && e.boundary.qualified_profile == PROFILE
                && e.environment.profile == PROFILE
                && e.dataset.digest == l.dataset_sha256
                && e.dataset.logical_retained_bytes == drill.logical_payload_bytes,
            "field evidence does not match this profile, dataset or retained history",
        )?;
        let series = e
            .verification
            .as_ref()
            .ok_or_else(|| GoalError::Invalid("no release verification".into()))?;
        require(
            series.subject_sha256 == self.manifest_sha256
                && series.plan_sha256 == self.plan_sha256
                && series.reports.len() == SUITES.len(),
            "wrong release subject, plan or suite inventory",
        )?;
        let artifacts = &e.integrity.artifact_digests;
        for d in [
            &self.binary_sha256,
            &self.manifest_sha256,
            &self.plan_sha256,
            &l.setup_sha256,
            &l.dataset_sha256,
            &drill.drill_sha256,
        ] {
            require(
                is_sha256(d) && artifacts.contains(d),
                "missing release artifact binding",
            )?;
        }
        for &(name, _) in SUITES {
            let planned = &l.suite_cases[name];
            let report = series
                .reports
                .iter()
                .find(|s| s.name == name)
                .ok_or_else(|| GoalError::Invalid(format!("missing release suite {name}")))?;
            let raw = read(name)?;
            require(
                sha256_hex(&raw) == report.results_sha256,
                "release suite digest changed",
            )?;
            let results: Results = serde_json::from_slice(&raw)?;
            require(
                results.schema == "qoredb-goals/release-results/v1"
                    && results.name == name
                    && results.subject_sha256 == self.manifest_sha256
                    && results.plan_sha256 == self.plan_sha256
                    && results.setup_sha256 == l.setup_sha256
                    && results.dataset_sha256 == l.dataset_sha256
                    && results.run_id == e.run_id,
                "release suite belongs to another run or installation",
            )?;
            let mut seen = BTreeSet::new();
            require(
                report.planned == planned.len() as u64
                    && results.cases.iter().all(|c| {
                        planned.contains(&c.id)
                            && seen.insert(c.id.as_str())
                            && !c.observation.trim().is_empty()
                    })
                    && results.cases.len() as u64 == report.checked
                    && results.cases.iter().filter(|c| !c.passed).count() as u64 == report.failed,
                "invalid release suite observations or totals",
            )?;
        }
        for (name, _, limit, direction) in plan.metrics(l) {
            if let Some(bound) = e.bounds.get(name) {
                require(
                    bound.direction == direction && bound.limit == limit as f64,
                    &format!("{name} bound changed since staging"),
                )?;
            }
            if let Some(metric) = e.metric(name) {
                require(
                    metric.value.is_finite()
                        && metric.value > 0.0
                        && metric.value.fract() == 0.0
                        && metric.value <= ((1u64 << 53) as f64),
                    &format!("invalid {name} quantity"),
                )?;
            }
        }
        if let Some(disk) = e.metric("peak_disk_bytes") {
            require(
                disk.value >= drill.minimum_peak_bytes as f64,
                "omitted primary, backup or restore space",
            )?;
        }
        Ok(())
    }

    /// Reviews pinned evidence only. Publication and approval are not operations of this API.
    pub fn review(
        &self,
        plan_raw: &[u8],
        drill: Option<&Drill>,
        evidence: Option<&Evidence>,
        read: impl FnMut(&str) -> Result<Vec<u8>>,
    ) -> Result<Review> {
        require(
            sha256_hex(plan_raw) == self.plan_sha256
                && is_sha256(&self.manifest_sha256)
                && is_sha256(&self.binary_sha256),
            "release identity changed",
        )?;
        let plan = Plan::parse(plan_raw)?;
        require(
            drill.is_none_or(|d| d.binary_sha256 == self.binary_sha256),
            "release audit belongs to another executable",
        )?;
        let mut blockers = Vec::new();
        let mut failed = false;
        if !self.store_passed {
            blockers.push("store regression failed".into());
            failed = true;
        }
        if !self.performance_passed {
            blockers.push("paired performance regression failed".into());
            failed = true;
        }
        if plan.limits.is_none() {
            blockers.push("operating limits and installation not frozen".into());
        }
        let retained = drill.map_or(0, |d| d.logical_payload_bytes);
        let missing_logical_bytes = plan.target_logical_bytes.saturating_sub(retained);
        if drill.is_none() {
            blockers.push(
                "full source, backup, verification, restore and restored audit missing".into(),
            );
        } else if missing_logical_bytes != 0 {
            blockers.push(format!(
                "drill falls short by {missing_logical_bytes} logical bytes"
            ));
        }
        if let (Some(d), Some(l)) = (drill, &plan.limits)
            && u128::from(d.minimum_peak_bytes) * 100
                > u128::from(l.provisioned_bytes) * u128::from(100 - plan.reserve_percent)
        {
            blockers.push("three-copy footprint exceeds provisioned space after reserve".into());
            failed = true;
        }
        let assessment = if let Some(e) = evidence {
            let d = drill.ok_or_else(|| {
                GoalError::Invalid("release evidence requires a matching --drill".into())
            })?;
            self.bind(&plan, d, e, read)?;
            if e.outcomes.accepted != e.outcomes.independently_accepted {
                blockers.push("not all accepted outcomes were independently reconciled".into());
                failed = true;
            }
            if e.safety.iter().any(|s| !s.passed) {
                blockers.push("a declared safety check failed".into());
                failed = true;
            }
            let result = evaluate(&plan.gate()?, e)?;
            failed |= result.outcome == AssessmentOutcome::Refuted;
            blockers.extend(result.failures().map(|f| format!("{}: {}", f.id, f.detail)));
            Some(result)
        } else {
            blockers.push("independent field evidence and release suites missing".into());
            None
        };
        let outcome = if failed {
            AssessmentOutcome::Refuted
        } else if blockers.is_empty() {
            AssessmentOutcome::EligibleForReview
        } else {
            AssessmentOutcome::Incomplete
        };
        Ok(Review {
            outcome,
            blockers,
            assessment,
            missing_logical_bytes,
        })
    }
}
