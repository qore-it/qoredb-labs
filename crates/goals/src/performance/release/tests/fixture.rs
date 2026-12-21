//! Build a real nine-pair report and retain its files in memory.

use std::collections::BTreeMap;
use std::path::Path;

use qoredb_goals::GoalError;
use qoredb_goals::canonical::sha256_hex;
use serde_json::Value;

use crate::bench_server::report::{Artifact, Report as BenchReport};
use crate::performance::Side;
use crate::performance::plan::Artifact as PlanArtifact;
use crate::performance::release::{self, PLAN_BYTES};
use crate::performance::report::{self, Report};
use crate::performance::tests::harness::{Spec, compare_with};
use crate::performance::tests::support::{Sample, artifact, sha};

#[derive(Clone)]
pub(crate) struct Fixture {
    pub raw: Vec<u8>,
    pub files: BTreeMap<String, Vec<u8>>,
    pub candidate_sha256: String,
    pub candidate_bytes: u64,
    pub control_sha256: String,
    pub root: String,
}

pub(crate) fn build(control: Spec, candidate: Spec) -> Fixture {
    let (plan, plan_sha256) = release::pinned_plan().expect("pinned plan");
    let control_artifact = spec_artifact(&control, Side::Baseline);
    let candidate_artifact = spec_artifact(&candidate, Side::Candidate);
    let run = compare_with(&plan, control, candidate).expect("synthetic comparison");
    let work = Path::new(&run.outcome.scenarios[0].pairs[0].baseline.report_path)
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let plan_artifact = PlanArtifact {
        path: "/pinned/release-performance.json".into(),
        sha256: plan_sha256,
        bytes: PLAN_BYTES,
        builtin: false,
    };
    let report = Report::new(
        &plan,
        plan_artifact,
        control_artifact.clone(),
        candidate_artifact.clone(),
        run.outcome,
        &work,
    );
    let raw = report::encoded(&report).expect("encode report");
    let mut files = BTreeMap::new();
    for (index, scenario) in report.scenarios.iter().enumerate() {
        for pair in &scenario.pairs {
            for (side, row) in [
                (Side::Baseline, &pair.baseline),
                (Side::Candidate, &pair.candidate),
            ] {
                let rel = release::report_relpath(index, pair.repetition, side);
                let bytes = std::fs::read(&row.report_path).expect("read synthetic report");
                files.insert(rel, bytes);
            }
        }
    }
    Fixture {
        raw,
        files,
        candidate_sha256: candidate_artifact.sha256,
        candidate_bytes: candidate_artifact.bytes,
        control_sha256: control_artifact.sha256,
        root: work.display().to_string(),
    }
}

fn spec_artifact(spec: &Spec, side: Side) -> Artifact {
    artifact(&sha(spec.sha), &format!("{}-{}", spec.path, side.label()))
}

pub(crate) fn steady() -> Fixture {
    build(
        Spec::steady(vec![Sample::steady(); 9]),
        Spec::candidate(vec![Sample::steady(); 9]),
    )
}

pub(crate) fn same_executable() -> Fixture {
    build(
        Spec::steady(vec![Sample::steady(); 9]),
        Spec {
            sha: 'a',
            path: "/same/qoredb".into(),
            ..Spec::candidate(vec![Sample::steady(); 9])
        },
    )
}

pub(crate) fn gated_regression() -> Fixture {
    build(
        Spec::steady(vec![Sample::steady(); 9]),
        Spec::candidate(vec![Sample::steady(); 9])
            .modes(Sample::steady(), Sample::with_rate(100.0)),
    )
}

pub(crate) fn ungated_regression() -> Fixture {
    build(
        Spec::steady(vec![Sample::steady(); 9]),
        Spec::candidate(vec![Sample::steady(); 9])
            .modes(Sample::with_rate(100.0), Sample::steady()),
    )
}

impl Fixture {
    pub(crate) fn report(&self) -> Report {
        serde_json::from_slice(&self.raw).expect("fixture report decodes")
    }

    pub(crate) fn encoded(report: &Report) -> Vec<u8> {
        report::encoded(report).expect("report encodes")
    }

    pub(crate) fn with_report(&self, edit: impl FnOnce(&mut Report)) -> Self {
        let mut report = self.report();
        edit(&mut report);
        let mut next = self.clone();
        next.raw = Self::encoded(&report);
        next
    }

    pub(crate) fn with_bench(&self, rel: &str, edit: impl FnOnce(&mut BenchReport)) -> Self {
        let mut next = self.clone();
        let mut bench: BenchReport =
            serde_json::from_slice(&self.files[rel]).expect("fixture bench decodes");
        edit(&mut bench);
        let bytes = crate::bench_server::report::encoded(&bench).expect("bench encodes");
        next.files.insert(rel.into(), bytes);
        next
    }

    pub(crate) fn with_bench_digest_updated(
        &self,
        rel: &str,
        edit: impl FnOnce(&mut BenchReport),
    ) -> Self {
        let mut next = self.with_bench(rel, edit);
        let bytes = next.files[rel].clone();
        let digest = sha256_hex(&bytes);
        let suffix = format!("/{rel}");
        let mut report = next.report();
        for scenario in &mut report.scenarios {
            for pair in &mut scenario.pairs {
                for row in [&mut pair.baseline, &mut pair.candidate] {
                    if row.report_path.ends_with(&suffix) {
                        row.report_sha256 = digest.clone();
                        row.report_bytes = bytes.len() as u64;
                    }
                }
            }
        }
        next.raw = Self::encoded(&report);
        next
    }

    pub(crate) fn relocated(&self, new_root: &str) -> Self {
        let mut next = self.clone();
        let new_root = Path::new(new_root);
        let mut files = BTreeMap::new();
        for (rel, bytes) in &self.files {
            let mut bench: BenchReport =
                serde_json::from_slice(bytes).expect("fixture bench decodes");
            let parent = Path::new(rel).parent().unwrap();
            bench.work = new_root.join(parent).display().to_string();
            files.insert(
                rel.clone(),
                crate::bench_server::report::encoded(&bench).expect("relocated bench encodes"),
            );
        }
        next.files = files;
        let old_root = Path::new(&next.root).to_path_buf();
        let mut report = next.report();
        for scenario in &mut report.scenarios {
            for pair in &mut scenario.pairs {
                for row in [&mut pair.baseline, &mut pair.candidate] {
                    let rel = Path::new(&row.report_path)
                        .strip_prefix(&old_root)
                        .expect("path under old root")
                        .to_path_buf();
                    let rel_text = rel.to_string_lossy().replace('\\', "/");
                    row.report_path = new_root.join(&rel).display().to_string();
                    row.report_sha256 = sha256_hex(&next.files[&rel_text]);
                    row.report_bytes = next.files[&rel_text].len() as u64;
                }
            }
        }
        report.work = new_root.display().to_string();
        next.root = new_root.display().to_string();
        next.raw = Self::encoded(&report);
        next
    }

    pub(crate) fn replay(&self) -> Result<Value, GoalError> {
        release::summary(
            &self.candidate_sha256,
            self.candidate_bytes,
            &self.raw,
            |path| {
                self.files
                    .get(path)
                    .cloned()
                    .ok_or_else(|| GoalError::NotFound(format!("missing {path}")))
            },
        )
    }
}
