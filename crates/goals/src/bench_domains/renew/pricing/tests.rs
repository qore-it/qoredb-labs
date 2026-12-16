//! Known schedules, orderings and rejections for the renewal price.
mod fixture;
mod known;
mod rejected;

use super::Input;
use qoredb_goals::GoalError;
use serde_json::Value;

fn number(value: &Value, path: &str) -> u64 {
    value
        .pointer(path)
        .and_then(Value::as_u64)
        .unwrap_or_else(|| panic!("missing {path}"))
}

fn flag(value: &Value, path: &str) -> bool {
    value
        .pointer(path)
        .and_then(Value::as_bool)
        .unwrap_or_else(|| panic!("missing {path}"))
}

fn price(arm: &fixture::Arm, input: &Input) -> Value {
    super::assess(&arm.value(), input).expect("a valid arm and input price")
}

fn rejection(arm: &Value, input: &Input) -> String {
    match super::assess(arm, input) {
        Err(GoalError::Invalid(message)) => message,
        Err(other) => panic!("expected a refusal, got {other}"),
        Ok(_) => panic!("expected a refusal, got a price"),
    }
}
