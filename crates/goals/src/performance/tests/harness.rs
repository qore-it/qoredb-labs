//! Shared synthetic harness: two targets and one ordered call log.

use std::cell::RefCell;
use std::rc::Rc;

use qoredb_goals::GoalError;

use super::super::Side;
use super::super::compare::{self, Outcome};
use super::super::plan::Plan;
use super::support::{Behaviour, Sample, Synthetic, artifact, sha};

pub(crate) type Log = Rc<RefCell<Vec<(Side, std::path::PathBuf)>>>;

#[derive(Clone)]
pub(crate) struct Spec {
    pub sha: char,
    pub path: String,
    pub samples: Vec<Sample>,
    pub behaviour: Behaviour,
    pub modes: Option<(Sample, Sample)>,
}

impl Spec {
    pub(crate) fn steady(samples: Vec<Sample>) -> Self {
        Self {
            sha: 'a',
            path: "/qoredb".into(),
            samples,
            behaviour: Behaviour::honest(),
            modes: None,
        }
    }

    pub(crate) fn candidate(samples: Vec<Sample>) -> Self {
        Self {
            sha: 'b',
            ..Self::steady(samples)
        }
    }

    pub(crate) fn behaviour(mut self, behaviour: Behaviour) -> Self {
        self.behaviour = behaviour;
        self
    }

    pub(crate) fn modes(mut self, serial: Sample, concurrent: Sample) -> Self {
        self.modes = Some((serial, concurrent));
        self
    }

    pub(crate) fn build(&self, side: Side, log: &Log) -> Synthetic {
        let mut target = Synthetic::new(
            side,
            artifact(&sha(self.sha), &format!("{}-{}", self.path, side.label())),
            self.samples.clone(),
            self.behaviour,
            log.clone(),
        );
        target.modes = self.modes;
        target
    }
}

#[derive(Debug)]
pub(crate) struct Run {
    pub outcome: Outcome,
    pub log: Log,
    pub _dir: tempfile::TempDir,
}

pub(crate) fn compare_with(plan: &Plan, control: Spec, candidate: Spec) -> Result<Run, GoalError> {
    let dir = tempfile::tempdir()?;
    let work = dir.path().join("work");
    std::fs::create_dir(&work)?;
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    let control = control.build(Side::Baseline, &log);
    let candidate = candidate.build(Side::Candidate, &log);
    let outcome = compare::compare(plan, &control, &candidate, &work)?;
    Ok(Run {
        outcome,
        log,
        _dir: dir,
    })
}

pub(crate) fn honest_pair(
    plan: &Plan,
    baseline: Vec<Sample>,
    candidate: Vec<Sample>,
) -> Result<Run, GoalError> {
    compare_with(plan, Spec::steady(baseline), Spec::candidate(candidate))
}

pub(crate) fn steady(plan: &Plan) -> Result<Run, GoalError> {
    honest_pair(plan, vec![Sample::steady(); 3], vec![Sample::steady(); 3])
}
