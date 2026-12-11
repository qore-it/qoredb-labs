//! Config, geometry and per-cell admissibility checks.
//!
//! Every bound is derived from the declared fields; nothing here trusts a prose
//! note, a runner summary or a shell command.

use super::GateError;
use super::types::{Cell, Config, DebtAge, Limits, StudyReport};

pub fn validate_config(study: &StudyReport) -> Result<(), GateError> {
    let config = &study.config;
    if config.offered_cycles == 0 {
        return Err(GateError::Malformed(
            "config.offered_cycles must be at least 1".into(),
        ));
    }
    if config.ops_per_cycle == 0 {
        return Err(GateError::Malformed(
            "config.ops_per_cycle must be at least 1".into(),
        ));
    }
    if config.audit_rows == 0 || config.audit_interval_us == 0 {
        return Err(GateError::Malformed(
            "config.audit_rows and config.audit_interval_us must both be positive".into(),
        ));
    }
    if let Some(repeats) = config.repeats
        && !(1..=20).contains(&repeats)
    {
        return Err(GateError::Malformed(
            "config.repeats must be in 1..=20".into(),
        ));
    }
    if let Some(digest) = &config.input_digest
        && !is_lower_hex_64(digest)
    {
        return Err(GateError::Malformed(
            "config.input_digest is not 64 lowercase hex characters".into(),
        ));
    }
    if config
        .offered_cycles
        .checked_mul(config.ops_per_cycle)
        .is_none()
    {
        return Err(GateError::Malformed(
            "config.offered_cycles * config.ops_per_cycle overflows u64".into(),
        ));
    }
    Ok(())
}

pub fn offered_ops(config: &Config) -> u64 {
    config.offered_cycles * config.ops_per_cycle
}

pub fn is_lower_hex_64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Admissibility result for one cell.
///
/// `reasons` are evidence or measurement failures; `deficits` are failures that
/// show the arm did less foreground work or verification than it offered.
#[derive(Debug, Clone)]
pub struct CellCheck {
    pub admissible: bool,
    pub reasons: Vec<String>,
    pub deficits: Vec<String>,
    pub p99_ns: Option<u64>,
    pub final_head: u64,
    pub audited_through: u64,
    pub target_head: u64,
    pub debt: Option<u64>,
    pub debt_age: Option<DebtAge>,
    pub peak_lag_growth: u64,
}

pub fn audit_cell(cell: &Cell, config: &Config, limits: &Limits) -> CellCheck {
    let mut reasons = Vec::new();
    let mut deficits = Vec::new();

    let expected_offered = offered_ops(config);
    if cell.offered_ops != expected_offered {
        reasons.push(format!(
            "offered_ops {} differs from offered_cycles {} x ops_per_cycle {} = {}",
            cell.offered_ops, config.offered_cycles, config.ops_per_cycle, expected_offered
        ));
    }
    if cell.offered_ops == 0 {
        reasons.push("offered_ops is zero".into());
    }
    if cell.completed_ops > cell.offered_ops {
        reasons.push(format!(
            "completed_ops {} exceeds offered_ops {}",
            cell.completed_ops, cell.offered_ops
        ));
    } else if cell.completed_ops < cell.offered_ops {
        deficits.push(format!(
            "completed_ops {} is below offered_ops {}: the arm did less work than offered",
            cell.completed_ops, cell.offered_ops
        ));
    }
    if cell.completed_ops == 0 {
        deficits.push("completed_ops is zero: no-work completion".into());
    }
    if cell.error_count > 0 {
        reasons.push(format!("error_count is {}", cell.error_count));
    }
    if !cell.oracle_ok {
        reasons.push("oracle_ok is false".into());
    }
    if !cell.bounded {
        reasons.push("bounded is false".into());
    }
    match cell.committed.cmp(&config.offered_cycles) {
        std::cmp::Ordering::Less => deficits.push(format!(
            "committed {} is below the {} offered writes",
            cell.committed, config.offered_cycles
        )),
        std::cmp::Ordering::Greater => reasons.push(format!(
            "committed {} exceeds the {} offered writes",
            cell.committed, config.offered_cycles
        )),
        std::cmp::Ordering::Equal => {}
    }

    match config.initial_transactions.checked_add(cell.committed) {
        None => reasons.push("initial_transactions + committed overflows u64".into()),
        Some(expected) if expected == cell.final_head => {}
        Some(expected) => {
            let direction = if cell.final_head < expected {
                "lost"
            } else {
                "forged"
            };
            reasons.push(format!(
                "{direction} head advancement: final_head {} vs initial {} + committed {} = {}",
                cell.final_head, config.initial_transactions, cell.committed, expected
            ));
        }
    }

    if cell.audit.target_head != cell.final_head {
        if cell.audit.target_head < cell.final_head {
            deficits.push(format!(
                "audit target_head {} is frozen before final_head {}",
                cell.audit.target_head, cell.final_head
            ));
        } else {
            reasons.push(format!(
                "audit target_head {} is beyond final_head {}",
                cell.audit.target_head, cell.final_head
            ));
        }
    }
    if cell.audit.audited_through > cell.final_head {
        deficits.push(format!(
            "audited_through {} is beyond final_head {}",
            cell.audit.audited_through, cell.final_head
        ));
    }
    if cell.audit.audited_through == 0 && cell.final_head > 0 {
        deficits.push(format!(
            "empty audit: audited_through 0 with final_head {}",
            cell.final_head
        ));
    }

    // Debt is derived, never read from a runner summary.
    let debt = (cell.audit.audited_through <= cell.final_head)
        .then(|| cell.final_head - cell.audit.audited_through);
    if let Some(debt) = debt
        && debt > limits.max_unverified
    {
        deficits.push(format!(
            "unverified debt {debt} exceeds operator bound {}",
            limits.max_unverified
        ));
    }

    if cell.audit.pages == 0 {
        deficits.push("audit pages is zero: empty completion".into());
    } else if cell.audit.pages > cell.audit.audited_through {
        deficits.push(format!(
            "{} nonempty audit pages cannot verify only {} transactions",
            cell.audit.pages, cell.audit.audited_through
        ));
    }
    match config.audit_rows.checked_mul(cell.audit.pages) {
        None => reasons.push("audit_rows x pages overflows u64".into()),
        Some(capacity) if cell.audit.audited_through > capacity => {
            deficits.push(format!(
                "audited_through {} exceeds pages {} x audit_rows {} = {}",
                cell.audit.audited_through, cell.audit.pages, config.audit_rows, capacity
            ));
        }
        Some(_) => {}
    }
    if cell.audit.service_ns == 0 {
        reasons.push("audit service_ns is zero".into());
    }
    if cell.audit.decoded_bytes == 0 && cell.audit.audited_through > 0 {
        reasons.push("decoded_bytes is zero while audited_through is above zero".into());
    }
    if let Some(error) = &cell.audit.error.0 {
        reasons.push(format!("audit lane reported error: {error}"));
    }

    if cell.audit.peak_lag > cell.audit.target_head {
        reasons.push(format!(
            "peak_lag {} exceeds target_head {}",
            cell.audit.peak_lag, cell.audit.target_head
        ));
    }
    if cell.audit.peak_lag < config.initial_transactions {
        deficits.push(format!(
            "peak_lag {} omits the initial debt of {} transactions",
            cell.audit.peak_lag, config.initial_transactions
        ));
    }
    let peak_lag_growth = cell
        .audit
        .peak_lag
        .saturating_sub(config.initial_transactions);
    match config
        .initial_transactions
        .checked_add(limits.max_peak_growth)
    {
        None => reasons.push("initial_transactions + max_peak_growth overflows u64".into()),
        Some(bound) if cell.audit.peak_lag > bound => {
            deficits.push(format!(
                "peak audit lag {} exceeds initial {} + operator bound {} = {}",
                cell.audit.peak_lag, config.initial_transactions, limits.max_peak_growth, bound
            ));
        }
        Some(_) => {}
    }
    if let Some(debt) = debt
        && cell.audit.peak_lag < debt
    {
        deficits.push(format!(
            "peak_lag {} is below final debt {}: progress is understated or inconsistent",
            cell.audit.peak_lag, debt
        ));
    }

    match cell.p99_ns.0 {
        None => reasons.push("p99_ns is null".into()),
        Some(0) => reasons.push("p99_ns is zero".into()),
        Some(_) => {}
    }

    super::age::check(cell, debt, limits, &mut reasons, &mut deficits);
    let admissible = reasons.is_empty() && deficits.is_empty();
    CellCheck {
        admissible,
        reasons,
        deficits,
        p99_ns: cell.p99_ns.0,
        final_head: cell.final_head,
        audited_through: cell.audit.audited_through,
        target_head: cell.audit.target_head,
        debt,
        debt_age: cell.audit.debt_age,
        peak_lag_growth,
    }
}
