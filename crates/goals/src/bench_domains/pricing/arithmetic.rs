//! Checked integer arithmetic for the coded-media price.
use qoredb_goals::GoalError;
use serde_json::Value;

pub(super) const SERVICE_WINDOW_US: u64 = 800_000;

pub(super) type Result<T> = std::result::Result<T, GoalError>;

pub(super) fn invalid<T>(message: impl Into<String>) -> Result<T> {
    Err(GoalError::Invalid(message.into()))
}

pub(super) fn field(value: Option<&Value>, what: &str) -> Result<u64> {
    value
        .and_then(Value::as_u64)
        .ok_or_else(|| GoalError::Invalid(format!("missing or invalid {what}")))
}

pub(super) fn text<'a>(value: Option<&'a Value>, what: &str) -> Result<&'a str> {
    value
        .and_then(Value::as_str)
        .ok_or_else(|| GoalError::Invalid(format!("missing or invalid {what}")))
}

pub(super) fn items<'a>(value: Option<&'a Value>, what: &str) -> Result<&'a [Value]> {
    value
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| GoalError::Invalid(format!("missing {what} array")))
}

pub(super) fn add(parts: &[u64], what: &str) -> Result<u64> {
    let total: u128 = parts.iter().map(|&n| u128::from(n)).sum();
    u64::try_from(total).map_err(|_| GoalError::Invalid(format!("{what} overflow")))
}

pub(super) fn mul(a: u64, b: u64, what: &str) -> Result<u64> {
    u64::try_from(u128::from(a) * u128::from(b))
        .map_err(|_| GoalError::Invalid(format!("{what} overflow")))
}

pub(super) fn scale(bytes: u64, numerator: u64, denominator: u64, what: &str) -> Result<u64> {
    if denominator == 0 {
        return invalid(format!("missing {what} denominator"));
    }
    u64::try_from((u128::from(bytes) * u128::from(numerator)).div_ceil(u128::from(denominator)))
        .map_err(|_| GoalError::Invalid(format!("{what} overflow")))
}

pub(super) fn fraction(value: u64, numerator: u64, denominator: u64, what: &str) -> Result<u64> {
    if denominator == 0 {
        return invalid(format!("missing {what} denominator"));
    }
    u64::try_from(u128::from(value) * u128::from(numerator) / u128::from(denominator))
        .map_err(|_| GoalError::Invalid(format!("{what} overflow")))
}

pub(super) fn rate(bytes: u64, history: u64, logical: u64, seconds: u64) -> Result<u64> {
    if logical == 0 || seconds == 0 {
        return invalid("missing rate denominator");
    }
    u64::try_from(
        (u128::from(bytes) * u128::from(history))
            .div_ceil(u128::from(logical) * u128::from(seconds)),
    )
    .map_err(|_| GoalError::Invalid("full-cost rate overflow".into()))
}

/// Worker sets needed for one service pass per logical sample, at 80%.
pub(super) fn sets(history: u64, logical: u64, seconds: u64, service_us: u64) -> Result<u64> {
    if logical == 0 || seconds == 0 {
        return invalid("missing worker floor denominator");
    }
    let demand = u128::from(history) * u128::from(service_us);
    let window = u128::from(seconds) * u128::from(SERVICE_WINDOW_US);
    u64::try_from(demand.div_ceil(u128::from(logical)).div_ceil(window))
        .map_err(|_| GoalError::Invalid("worker floor overflow".into()))
}

pub(super) fn sum_numbers(values: &[Value], what: &str) -> Result<u64> {
    let mut total = 0u128;
    for value in values {
        total += u128::from(field(Some(value), what)?);
    }
    u64::try_from(total).map_err(|_| GoalError::Invalid(format!("{what} overflow")))
}
