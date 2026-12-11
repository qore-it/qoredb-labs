//! Independent comparator for matched audit studies.
//!
//! The gate decides whether a report shows a substantive p99 gain that cannot be
//! explained by doing less work or less verification. It never runs an engine
//! workload and never trusts a prose summary.

mod age;
pub mod compare;
pub mod digest;
pub mod report;
pub mod types;
pub mod validate;

pub use compare::{Decision, Disposition};
pub use report::GateOutput;
pub use types::{DEFAULT_MAX_PEAK_GROWTH, Limits, StudyReport};

#[derive(Debug)]
pub enum GateError {
    Malformed(String),
}

impl std::fmt::Display for GateError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Malformed(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for GateError {}

pub fn evaluate(
    study: StudyReport,
    limits: Limits,
    report_digest: String,
) -> Result<GateOutput, GateError> {
    if study.schema != types::STUDY_SCHEMA {
        return Err(GateError::Malformed(format!(
            "unexpected schema {:?}; expected {:?}",
            study.schema,
            types::STUDY_SCHEMA
        )));
    }
    if study.claim != types::CLAIM_NONE {
        return Err(GateError::Malformed(format!(
            "claim {:?} is outside the contract; this gate only checks claim \"none\"",
            study.claim
        )));
    }
    validate::validate_config(&study)?;
    for cell in &study.cells {
        if !validate::is_lower_hex_64(&cell.input_digest) {
            return Err(GateError::Malformed(format!(
                "cell repeat {} {:?} lane {:?}: input_digest is not 64 lowercase hex characters",
                cell.repeat, cell.recovery_mode, cell.lane
            )));
        }
        if study
            .config
            .repeats
            .is_some_and(|repeats| cell.repeat >= repeats)
        {
            return Err(GateError::Malformed(format!(
                "cell repeat {} is outside config.repeats",
                cell.repeat
            )));
        }
        if study
            .config
            .input_digest
            .as_ref()
            .is_some_and(|digest| *digest != cell.input_digest)
        {
            return Err(GateError::Malformed(format!(
                "cell repeat {} {:?} lane {:?}: input_digest differs from config.input_digest",
                cell.repeat, cell.recovery_mode, cell.lane
            )));
        }
    }

    let pairs = compare::build_pairs(&study, &limits)?;
    let summaries = compare::summarize(&pairs);
    let (mut status, mut diagnostics) = compare::decide(&pairs, study.ok);
    if let Some(repeats) = study.config.repeats
        && pairs.len() as u64 != repeats * 2
    {
        if status == Decision::SubstantiveImprovement {
            status = Decision::Inconclusive;
            diagnostics.clear();
        }
        diagnostics.push(format!(
            "declared matrix requires {} mode/repeat pairs, found {}",
            repeats * 2,
            pairs.len()
        ));
    }
    let disposition = if status == Decision::SubstantiveImprovement {
        Disposition::SupportCandidate
    } else {
        Disposition::KeepIncumbent
    };

    Ok(GateOutput {
        schema: report::GATE_SCHEMA,
        status,
        disposition,
        claim: report::GATE_CLAIM,
        scope: report::GATE_SCOPE,
        report_digest,
        limits,
        runner: report::RunnerReport {
            schema: study.schema,
            claim: study.claim,
            ok: study.ok,
        },
        config: study.config,
        pairs,
        summaries,
        diagnostics,
        limitations: report::LIMITATIONS.to_vec(),
    })
}
