//! Pairing, latency comparison, per-mode summaries and the scoped verdict.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use super::GateError;
use super::types::{Cell, DebtAge, Lane, Limits, RecoveryMode, StudyReport};
use super::validate::{CellCheck, audit_cell};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PairStatus {
    SubstantiveGain,
    InsufficientGain,
    NoGain,
    CandidateGaming,
    CandidateInadmissible,
    BaselineInadmissible,
    BothInadmissible,
    Unmatched,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    SubstantiveImprovement,
    Inconclusive,
    Refuted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    SupportCandidate,
    KeepIncumbent,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArmReport {
    pub lane: Lane,
    pub admissible: bool,
    pub p99_ns: Option<u64>,
    pub final_head: u64,
    pub target_head: u64,
    pub audited_through: u64,
    pub debt: Option<u64>,
    pub debt_age: Option<DebtAge>,
    pub peak_lag_growth: u64,
    pub reasons: Vec<String>,
    pub deficits: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PairReport {
    pub recovery_mode: RecoveryMode,
    pub repeat: u64,
    pub input_digest: String,
    pub inline: Option<ArmReport>,
    pub separate: Option<ArmReport>,
    pub gain_permille: Option<i64>,
    pub status: PairStatus,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModeSummary {
    pub recovery_mode: RecoveryMode,
    pub pairs: u64,
    pub admissible_pairs: u64,
    pub substantive_pairs: u64,
    pub gain_permille_min: Option<i64>,
    pub gain_permille_max: Option<i64>,
    pub inline_p99_ns_min: Option<u64>,
    pub inline_p99_ns_max: Option<u64>,
    pub separate_p99_ns_min: Option<u64>,
    pub separate_p99_ns_max: Option<u64>,
    pub inline_debt_max: Option<u64>,
    pub separate_debt_max: Option<u64>,
    pub separate_peak_lag_growth_max: Option<u64>,
}

impl ModeSummary {
    fn new(recovery_mode: RecoveryMode) -> Self {
        Self {
            recovery_mode,
            pairs: 0,
            admissible_pairs: 0,
            substantive_pairs: 0,
            gain_permille_min: None,
            gain_permille_max: None,
            inline_p99_ns_min: None,
            inline_p99_ns_max: None,
            separate_p99_ns_min: None,
            separate_p99_ns_max: None,
            inline_debt_max: None,
            separate_debt_max: None,
            separate_peak_lag_growth_max: None,
        }
    }
}

pub fn build_pairs(study: &StudyReport, limits: &Limits) -> Result<Vec<PairReport>, GateError> {
    let mut groups: BTreeMap<(RecoveryMode, u64, String), Vec<&Cell>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for cell in &study.cells {
        if !seen.insert((cell.recovery_mode, cell.repeat, cell.lane)) {
            return Err(GateError::Malformed(format!(
                "duplicate cell row for recovery_mode {:?}, repeat {}, lane {:?}",
                cell.recovery_mode, cell.repeat, cell.lane
            )));
        }
        groups
            .entry((cell.recovery_mode, cell.repeat, cell.input_digest.clone()))
            .or_default()
            .push(cell);
    }

    let mut pairs = Vec::with_capacity(groups.len());
    for ((mode, repeat, input_digest), cells) in groups {
        let inline_cell = cells.iter().copied().find(|cell| cell.lane == Lane::Inline);
        let separate_cell = cells
            .iter()
            .copied()
            .find(|cell| cell.lane == Lane::Separate);
        let inline = inline_cell.map(|cell| audit_cell(cell, &study.config, limits));
        let separate = separate_cell.map(|cell| audit_cell(cell, &study.config, limits));
        let (status, gain_permille, reasons) = classify(
            inline_cell,
            separate_cell,
            inline.as_ref(),
            separate.as_ref(),
            limits,
        );
        pairs.push(PairReport {
            recovery_mode: mode,
            repeat,
            input_digest,
            inline: inline.as_ref().map(|check| arm(Lane::Inline, check)),
            separate: separate.as_ref().map(|check| arm(Lane::Separate, check)),
            gain_permille,
            status,
            reasons,
        });
    }
    Ok(pairs)
}

fn arm(lane: Lane, check: &CellCheck) -> ArmReport {
    ArmReport {
        lane,
        admissible: check.admissible,
        p99_ns: check.p99_ns,
        final_head: check.final_head,
        target_head: check.target_head,
        audited_through: check.audited_through,
        debt: check.debt,
        debt_age: check.debt_age,
        peak_lag_growth: check.peak_lag_growth,
        reasons: check.reasons.clone(),
        deficits: check.deficits.clone(),
    }
}

fn guard_mismatch(inline: Option<&str>, separate: Option<&str>) -> bool {
    match (inline, separate) {
        (Some(inline), Some(separate)) => inline != separate,
        (None, None) => false,
        _ => true,
    }
}

fn classify(
    inline_cell: Option<&Cell>,
    separate_cell: Option<&Cell>,
    inline: Option<&CellCheck>,
    separate: Option<&CellCheck>,
    limits: &Limits,
) -> (PairStatus, Option<i64>, Vec<String>) {
    let mut reasons = Vec::new();
    let (inline, separate) = match (inline, separate) {
        (Some(inline), Some(separate)) => (inline, separate),
        (None, None) => {
            reasons.push("missing inline and separate arms at this geometry".into());
            return (PairStatus::Unmatched, None, reasons);
        }
        (None, Some(_)) => {
            reasons
                .push("missing inline arm at this recovery mode, repeat and input geometry".into());
            return (PairStatus::Unmatched, None, reasons);
        }
        (Some(_), None) => {
            reasons.push(
                "missing separate arm at this recovery mode, repeat and input geometry".into(),
            );
            return (PairStatus::Unmatched, None, reasons);
        }
    };

    if !inline.admissible {
        if !separate.admissible {
            reasons.push("both arms are inadmissible".into());
            return (PairStatus::BothInadmissible, None, reasons);
        }
        reasons.push("inline (baseline) arm is inadmissible".into());
        return (PairStatus::BaselineInadmissible, None, reasons);
    }

    let inline_guard = inline_cell.and_then(|cell| cell.guard.as_deref());
    let separate_guard = separate_cell.and_then(|cell| cell.guard.as_deref());
    if guard_mismatch(inline_guard, separate_guard) {
        reasons.push(format!(
            "verification guard mismatch: inline {inline_guard:?}, separate {separate_guard:?}"
        ));
        return (PairStatus::CandidateGaming, None, reasons);
    }

    if !separate.admissible {
        if separate.deficits.is_empty() {
            reasons.push("separate (candidate) arm is inadmissible for measurement reasons".into());
            return (PairStatus::CandidateInadmissible, None, reasons);
        }
        reasons.push(
            "separate (candidate) arm reports a work or verification deficit; its p99 cannot be credited"
                .into(),
        );
        return (PairStatus::CandidateGaming, None, reasons);
    }

    if inline.debt_age.is_some() != separate.debt_age.is_some() {
        reasons.push("only one arm measured audit debt age".into());
        return (PairStatus::CandidateInadmissible, None, reasons);
    }

    if let (Some(inline_debt), Some(separate_debt)) = (inline.debt, separate.debt) {
        let bound = inline_debt.saturating_add(limits.debt_tolerance);
        if separate_debt > bound {
            reasons.push(format!(
                "candidate debt {separate_debt} exceeds inline debt {inline_debt} + tolerance {} = {bound}",
                limits.debt_tolerance
            ));
            return (PairStatus::CandidateGaming, None, reasons);
        }
    }

    let (inline_p99, separate_p99) = match (inline.p99_ns, separate.p99_ns) {
        (Some(inline_p99), Some(separate_p99)) => (inline_p99, separate_p99),
        _ => {
            reasons.push("p99_ns is missing on an admissible arm".into());
            return (PairStatus::CandidateInadmissible, None, reasons);
        }
    };
    let gain = gain_permille(inline_p99, separate_p99);
    if separate_p99 >= inline_p99 {
        reasons.push(format!(
            "candidate p99 {separate_p99} ns is not below inline p99 {inline_p99} ns"
        ));
        return (PairStatus::NoGain, Some(gain), reasons);
    }
    if gain < 0 || (gain as u64) < limits.min_p99_gain_permille {
        reasons.push(format!(
            "candidate p99 gain {gain} permille is below the required {} permille",
            limits.min_p99_gain_permille
        ));
        return (PairStatus::InsufficientGain, Some(gain), reasons);
    }
    reasons.push(format!(
        "candidate p99 {separate_p99} ns beats inline p99 {inline_p99} ns by {gain} permille"
    ));
    (PairStatus::SubstantiveGain, Some(gain), reasons)
}

fn gain_permille(inline: u64, separate: u64) -> i64 {
    debug_assert!(inline > 0);
    let numerator = (i128::from(inline) - i128::from(separate)) * 1000;
    let value = numerator.div_euclid(i128::from(inline));
    i64::try_from(value).unwrap_or(if value.is_negative() {
        i64::MIN
    } else {
        i64::MAX
    })
}

pub fn summarize(pairs: &[PairReport]) -> Vec<ModeSummary> {
    let mut modes: BTreeMap<RecoveryMode, ModeSummary> = BTreeMap::new();
    for pair in pairs {
        let summary = modes
            .entry(pair.recovery_mode)
            .or_insert_with(|| ModeSummary::new(pair.recovery_mode));
        summary.pairs += 1;
        if pair.inline.as_ref().is_some_and(|arm| arm.admissible)
            && pair.separate.as_ref().is_some_and(|arm| arm.admissible)
        {
            summary.admissible_pairs += 1;
        }
        if pair.status == PairStatus::SubstantiveGain {
            summary.substantive_pairs += 1;
        }
        update_i64(
            &mut summary.gain_permille_min,
            &mut summary.gain_permille_max,
            pair.gain_permille,
        );
        for arm in [pair.inline.as_ref(), pair.separate.as_ref()] {
            let Some(arm) = arm else { continue };
            if arm.lane == Lane::Inline {
                update_u64(
                    &mut summary.inline_p99_ns_min,
                    &mut summary.inline_p99_ns_max,
                    arm.p99_ns,
                );
                update_max(&mut summary.inline_debt_max, arm.debt);
            } else {
                update_u64(
                    &mut summary.separate_p99_ns_min,
                    &mut summary.separate_p99_ns_max,
                    arm.p99_ns,
                );
                update_max(&mut summary.separate_debt_max, arm.debt);
                update_max(
                    &mut summary.separate_peak_lag_growth_max,
                    Some(arm.peak_lag_growth),
                );
            }
        }
    }
    modes.into_values().collect()
}

fn update_u64(min: &mut Option<u64>, max: &mut Option<u64>, value: Option<u64>) {
    if let Some(value) = value {
        *min = Some(min.map_or(value, |current| current.min(value)));
        *max = Some(max.map_or(value, |current| current.max(value)));
    }
}

fn update_i64(min: &mut Option<i64>, max: &mut Option<i64>, value: Option<i64>) {
    if let Some(value) = value {
        *min = Some(min.map_or(value, |current| current.min(value)));
        *max = Some(max.map_or(value, |current| current.max(value)));
    }
}

fn update_max(slot: &mut Option<u64>, value: Option<u64>) {
    if let Some(value) = value {
        *slot = Some(slot.map_or(value, |current| current.max(value)));
    }
}

pub fn decide(pairs: &[PairReport], runner_ok: bool) -> (Decision, Vec<String>) {
    let mut diagnostics = Vec::new();
    if !runner_ok {
        diagnostics.push("runner reported ok=false; the study is blocked and cannot select".into());
        return (Decision::Inconclusive, diagnostics);
    }
    if pairs.is_empty() {
        diagnostics.push("study contains no cells, so there is no matched pair to compare".into());
        return (Decision::Inconclusive, diagnostics);
    }

    let mut refuted = 0usize;
    let mut inconclusive = 0usize;
    let mut substantive = 0usize;
    for pair in pairs {
        match pair.status {
            PairStatus::SubstantiveGain => substantive += 1,
            PairStatus::NoGain | PairStatus::InsufficientGain | PairStatus::CandidateGaming => {
                refuted += 1;
            }
            _ => inconclusive += 1,
        }
    }
    if refuted > 0 {
        diagnostics.push(format!(
            "{refuted} of {} pairs refute a substantive gain (see pair statuses and reasons)",
            pairs.len()
        ));
        return (Decision::Refuted, diagnostics);
    }
    if inconclusive > 0 || substantive != pairs.len() {
        diagnostics.push(format!(
            "{} of {} pairs are not admissible matched comparisons; a study-wide gain is not established",
            inconclusive,
            pairs.len()
        ));
        return (Decision::Inconclusive, diagnostics);
    }
    diagnostics.push(format!(
        "all {} matched pairs show admissible p99 gains within the operator debt, cut and peak-lag bounds",
        pairs.len()
    ));
    (Decision::SubstantiveImprovement, diagnostics)
}
