//! Checked arithmetic for the renewal restart price.
use qoredb_goals::GoalError;
use serde_json::Value;

/// One service pass per logical sample is sized against this window.
pub(super) const SERVICE_WINDOW_US: u64 = 800_000;

pub(super) type Res<T> = std::result::Result<T, GoalError>;

pub(super) fn invalid<T>(message: impl Into<String>) -> Res<T> {
    Err(GoalError::Invalid(message.into()))
}

pub(super) fn require(condition: bool, message: &str) -> Res<()> {
    if condition { Ok(()) } else { invalid(message) }
}

pub(super) fn field(value: Option<&Value>, what: &str) -> Res<u64> {
    value
        .and_then(Value::as_u64)
        .ok_or_else(|| GoalError::Invalid(format!("missing or invalid {what}")))
}

pub(super) fn text<'a>(value: Option<&'a Value>, what: &str) -> Res<&'a str> {
    value
        .and_then(Value::as_str)
        .ok_or_else(|| GoalError::Invalid(format!("missing or invalid {what}")))
}

pub(super) fn add(parts: &[u64], what: &str) -> Res<u64> {
    let total: u128 = parts.iter().map(|&n| u128::from(n)).sum();
    u64::try_from(total).map_err(|_| GoalError::Invalid(format!("{what} overflow")))
}

pub(super) fn sub(larger: u64, smaller: u64, what: &str) -> Res<u64> {
    larger
        .checked_sub(smaller)
        .ok_or_else(|| GoalError::Invalid(format!("{what} underflow")))
}

pub(super) fn mul(a: u64, b: u64, what: &str) -> Res<u64> {
    u64::try_from(u128::from(a) * u128::from(b))
        .map_err(|_| GoalError::Invalid(format!("{what} overflow")))
}

/// Round a byte count up to a share, never down.
pub(super) fn scale(bytes: u64, numerator: u64, denominator: u64, what: &str) -> Res<u64> {
    if denominator == 0 {
        return invalid(format!("missing {what} denominator"));
    }
    u64::try_from((u128::from(bytes) * u128::from(numerator)).div_ceil(u128::from(denominator)))
        .map_err(|_| GoalError::Invalid(format!("{what} overflow")))
}

/// A share of a budget, rounded down so a screen is never easier than declared.
pub(super) fn fraction(value: u64, numerator: u64, denominator: u64, what: &str) -> Res<u64> {
    if denominator == 0 {
        return invalid(format!("missing {what} denominator"));
    }
    u64::try_from(u128::from(value) * u128::from(numerator) / u128::from(denominator))
        .map_err(|_| GoalError::Invalid(format!("{what} overflow")))
}

/// Bytes per logical sample normalised to the declared history and window.
pub(super) fn rate(bytes: u64, history: u64, logical: u64, seconds: u64) -> Res<u64> {
    if history == 0 || logical == 0 || seconds == 0 {
        return invalid("missing rate denominator");
    }
    u64::try_from(
        (u128::from(bytes) * u128::from(history))
            .div_ceil(u128::from(logical) * u128::from(seconds)),
    )
    .map_err(|_| GoalError::Invalid("full-cost rate overflow".into()))
}

/// Sample bytes a channel can carry in a window at a sustained rate.
pub(super) fn capacity(bps: u64, history: u64, logical: u64, seconds: u64) -> Res<u64> {
    if history == 0 {
        return invalid("missing capacity denominator");
    }
    let volume = (u128::from(bps) * u128::from(logical))
        .checked_mul(u128::from(seconds))
        .ok_or_else(|| GoalError::Invalid("capacity overflow".into()))?;
    u64::try_from(volume / u128::from(history))
        .map_err(|_| GoalError::Invalid("capacity overflow".into()))
}

/// Worker sets for one service pass per logical sample at 80% utilization.
pub(super) fn sets(history: u64, logical: u64, seconds: u64, service_us: u64) -> Res<u64> {
    if logical == 0 || seconds == 0 {
        return invalid("missing worker floor denominator");
    }
    let demand = u128::from(history) * u128::from(service_us);
    let window = u128::from(seconds) * u128::from(SERVICE_WINDOW_US);
    u64::try_from(demand.div_ceil(u128::from(logical)).div_ceil(window))
        .map_err(|_| GoalError::Invalid("worker floor overflow".into()))
}

/// A price fits a budget that has been multiplied by `num/den`, after the 20% reserve.
pub(super) fn fits(bps: u64, budget: u64, num: u64, den: u64) -> bool {
    u128::from(bps) * 5 * u128::from(den) <= u128::from(budget) * u128::from(num) * 4
}

/// A signed difference, so a plan that is cheaper than its comparator stays visible.
pub(super) fn difference(larger: u64, smaller: u64, what: &str) -> Res<i64> {
    i64::try_from(i128::from(larger) - i128::from(smaller))
        .map_err(|_| GoalError::Invalid(format!("{what} difference overflow")))
}
