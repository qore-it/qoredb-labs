//! Stable JSON output helpers. Every command writes JSON to stdout so operator
//! output is pipeable; human progress and diagnostics go to stderr.

use std::io::Write;

use serde::Serialize;
use serde_json::Value;

use crate::{Failure, Result};

pub fn to_value<T: Serialize>(value: &T) -> Result<Value> {
    serde_json::to_value(value).map_err(|error| Failure::new(error.to_string()))
}

pub fn emit(out: &mut dyn Write, value: &Value) -> Result<()> {
    serde_json::to_writer(&mut *out, value).map_err(|error| Failure::new(error.to_string()))?;
    out.write_all(b"\n")
        .map_err(|error| Failure::new(error.to_string()))?;
    out.flush().map_err(|error| Failure::new(error.to_string()))
}

pub fn emit_pretty(out: &mut dyn Write, value: &Value) -> Result<()> {
    let text =
        serde_json::to_string_pretty(value).map_err(|error| Failure::new(error.to_string()))?;
    out.write_all(text.as_bytes())
        .and_then(|()| out.write_all(b"\n"))
        .and_then(|()| out.flush())
        .map_err(|error| Failure::new(error.to_string()))
}

pub fn progress(err: &mut dyn Write, value: &Value) {
    let _ = serde_json::to_writer(&mut *err, value);
    let _ = err.write_all(b"\n");
    let _ = err.flush();
}

pub fn bytes_per_second(bytes: u64, elapsed: std::time::Duration) -> f64 {
    let seconds = elapsed.as_secs_f64();
    if seconds <= 0.0 {
        0.0
    } else {
        bytes as f64 / seconds
    }
}

pub fn rate(events: u64, elapsed: std::time::Duration) -> f64 {
    bytes_per_second(events, elapsed)
}

pub fn percentile_us(values: &[u64]) -> Value {
    if values.is_empty() {
        return serde_json::json!({"count": 0});
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let pick = |percent: f64| -> u64 {
        let index = ((sorted.len() as f64 - 1.0) * percent).round() as usize;
        sorted[index]
    };
    serde_json::json!({
        "count": sorted.len(),
        "p50": pick(0.50),
        "p90": pick(0.90),
        "p99": pick(0.99),
        "max": sorted[sorted.len() - 1],
    })
}
