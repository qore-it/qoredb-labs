//! Control tallies. A failed control makes every affected pair ineligible.

use qoredb::RecoveryMode;
use serde_json::{Value, json};

use super::child::Behavior;

#[derive(Default)]
pub struct Controls {
    variant_errors: u64,
    clean_total: u64,
    clean_zero: u64,
    kill_scan_total: u64,
    kill_scan_positive: u64,
    kill_quick_total: u64,
    kill_quick_zero: u64,
    staging_total: u64,
    staging_zero: u64,
    mode_total: u64,
    mode_ok: u64,
    signal_total: u64,
    signal_ok: u64,
    oracle_total: u64,
    oracle_ok: u64,
    bounded_total: u64,
    bounded_ok: u64,
}

pub struct Flags {
    pub mode_ok: bool,
    pub signal_ok: bool,
    pub oracle_ok: bool,
    pub bounded: bool,
}

impl Controls {
    pub fn record_error(&mut self) {
        self.variant_errors += 1;
    }

    pub fn summary(&self) -> Value {
        json!({
            "clean_no_callback": self.clean_zero == self.clean_total && self.clean_total > 0,
            "killed_scan_full_repair": self.kill_scan_positive == self.kill_scan_total && self.kill_scan_total > 0,
            "killed_quick_zero_callback": self.kill_quick_zero == self.kill_quick_total && self.kill_quick_total > 0,
            "fresh_prefix_staging_zero_callback": self.staging_zero == self.staging_total && self.staging_total > 0,
            "handoff_signal9_or_clean_exit": self.signal_ok == self.signal_total && self.signal_total > 0,
            "handoff_bounded": self.bounded_ok == self.bounded_total && self.bounded_total > 0,
            "oracles": self.oracle_total > 0 && self.oracle_ok == self.oracle_total,
        })
    }

    pub fn record(
        &mut self,
        mode: RecoveryMode,
        behavior: Behavior,
        callbacks: Option<u64>,
        flags: Flags,
    ) {
        self.mode_total += 1;
        self.mode_ok += u64::from(flags.mode_ok);
        self.signal_total += 1;
        self.signal_ok += u64::from(flags.signal_ok);
        self.oracle_total += 1;
        self.oracle_ok += u64::from(flags.oracle_ok);
        self.bounded_total += 1;
        self.bounded_ok += u64::from(flags.bounded);
        match behavior {
            Behavior::Clean => {
                self.clean_total += 1;
                self.clean_zero += u64::from(callbacks == Some(0));
            }
            Behavior::Kill if mode == RecoveryMode::Scan => {
                self.kill_scan_total += 1;
                self.kill_scan_positive += u64::from(callbacks.is_some_and(|count| count > 0));
            }
            Behavior::Kill => {
                self.kill_quick_total += 1;
                self.kill_quick_zero += u64::from(callbacks == Some(0));
            }
            Behavior::Staging => {
                self.staging_total += 1;
                self.staging_zero += u64::from(callbacks == Some(0));
            }
        }
    }

    pub fn checks(&self) -> Vec<Value> {
        let mut checks = Vec::new();
        push(
            &mut checks,
            "all_variants_completed",
            self.variant_errors == 0,
            self.variant_errors,
            "one or more study variants failed to complete",
        );
        push(
            &mut checks,
            "clean_close_no_full_repair_callback",
            self.clean_total > 0 && self.clean_zero == self.clean_total,
            self.clean_total - self.clean_zero,
            "a cleanly closed store invoked the full-repair callback",
        );
        push(
            &mut checks,
            "sigkill_scan_full_repair_callback",
            self.kill_scan_total > 0 && self.kill_scan_positive == self.kill_scan_total,
            self.kill_scan_total - self.kill_scan_positive,
            "a dirty Scan store did not invoke the full-repair callback",
        );
        push(
            &mut checks,
            "sigkill_quick_zero_callback",
            self.kill_quick_total > 0 && self.kill_quick_zero == self.kill_quick_total,
            self.kill_quick_total - self.kill_quick_zero,
            "a dirty AllocatorSnapshot store invoked a repair callback where a valid snapshot was expected",
        );
        push(
            &mut checks,
            "staging_after_clean_prefix_zero_callback",
            self.staging_total > 0 && self.staging_zero == self.staging_total,
            self.staging_total - self.staging_zero,
            "staging before any new commit after a clean prefix reused no valid snapshot",
        );
        push(
            &mut checks,
            "handoffs_signal9_or_clean_exit",
            self.signal_total > 0 && self.signal_ok == self.signal_total,
            self.signal_total - self.signal_ok,
            "a dirty handoff was not SIGKILL or a clean child did not exit successfully",
        );
        push(
            &mut checks,
            "handoffs_bounded",
            self.bounded_total > 0 && self.bounded_ok == self.bounded_total,
            self.bounded_total - self.bounded_ok,
            "a handoff exceeded the bounded handshake timeout",
        );
        push(
            &mut checks,
            "oracles_pass",
            self.oracle_total > 0 && self.oracle_ok == self.oracle_total,
            self.oracle_total - self.oracle_ok,
            "a correctness oracle failed",
        );
        push(
            &mut checks,
            "persisted_recovery_mode_matches",
            self.mode_total > 0 && self.mode_ok == self.mode_total,
            self.mode_total - self.mode_ok,
            "a reopened store reported a different recovery mode",
        );
        checks
    }
}

fn push(checks: &mut Vec<Value>, name: &str, ok: bool, failures: u64, detail: &str) {
    checks.push(json!({
        "name": name,
        "ok": ok,
        "failures": failures,
        "detail": if ok { Value::Null } else { Value::String(detail.into()) },
    }));
}
