//! Check tallies shared by the screen report.

use serde_json::{Value, json};

#[derive(Default)]
pub struct Tally {
    name: &'static str,
    checked: u64,
    failures: u64,
    first_failure: Option<String>,
}

impl Tally {
    pub fn new(name: &'static str) -> Self {
        Tally {
            name,
            ..Tally::default()
        }
    }

    pub fn record(&mut self, ok: bool, detail: impl Into<String>) {
        self.checked += 1;
        if !ok {
            self.failures += 1;
            if self.first_failure.is_none() {
                self.first_failure = Some(detail.into());
            }
        }
    }

    pub fn finish(&self, checks: &mut Vec<Value>) {
        checks.push(json!({
            "name": self.name,
            "ok": self.failures == 0,
            "checked": self.checked,
            "failures": self.failures,
            "detail": self.first_failure,
        }));
    }
}
