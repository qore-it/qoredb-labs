//! Study options, strict argument parsing and bounded deadline arithmetic.

use std::path::PathBuf;

use super::Result;
use super::SYNC_LOAD_FILE_BYTES;
use super::fixture::Fixture;

pub const DEFAULT_BASE: &str = "/tmp/opencode";
pub const DEFAULT_INITIAL_TRANSACTIONS: u64 = 256;
pub const DEFAULT_PAYLOAD_BYTES: usize = 32 * 1024;
pub const DEFAULT_ENTITIES: usize = 32;
pub const DEFAULT_CYCLES: u64 = 192;
pub const DEFAULT_PACED_INTERVAL_US: u64 = 4_000;
pub const DEFAULT_AUDIT_ROWS: usize = 32;
pub const DEFAULT_AUDIT_INTERVAL_US: u64 = 8_000;
pub const DEFAULT_MAX_WRITE_BYTES: u64 = 64 * 1024 * 1024;
pub const DEFAULT_MAX_CLIENT_OPS: u64 = 100_000;
pub const DEFAULT_MAX_EVIDENCE_BYTES: u64 = 4 * 1024 * 1024;
pub const DEFAULT_CACHE_BYTES: usize = 64 * 1024 * 1024;
pub const DEFAULT_SEED: u64 = 0x4155_4449_5420_2611;
pub const DEFAULT_REPEATS: u32 = 4;
pub const HARD_PEAK_BYTES: u64 = 1024 * 1024 * 1024;
pub const HARD_EVIDENCE_BYTES: u64 = 256 * 1024 * 1024;

pub const ROOT_BUDGET_NOTE: &str = "measured cell roots are removed as each cell completes; evidence files are bounded per cell and the workspace is removed only by --cleanup. Peak disk is bounded by one cell's root plus retained evidence.";

#[derive(Clone)]
pub struct Options {
    pub initial_transactions: u64,
    pub payload_bytes: usize,
    pub entities: usize,
    pub cycles: u64,
    pub paced_interval_us: u64,
    pub audit_rows: usize,
    pub audit_interval_us: u64,
    pub max_wall_ms: u64,
    pub max_write_bytes: u64,
    pub max_client_ops: u64,
    pub max_evidence_bytes: u64,
    pub cache_bytes: usize,
    pub seed: u64,
    pub repeats: u32,
    pub base: PathBuf,
    pub cleanup: bool,
    pub evidence: bool,
    pub pretty: bool,
    pub write_diagnostic: bool,
    pub sync_load_diagnostic: bool,
}

impl Options {
    pub fn parse(argv: &[String]) -> Result<Self> {
        let mut options = Self {
            initial_transactions: DEFAULT_INITIAL_TRANSACTIONS,
            payload_bytes: DEFAULT_PAYLOAD_BYTES,
            entities: DEFAULT_ENTITIES,
            cycles: DEFAULT_CYCLES,
            paced_interval_us: DEFAULT_PACED_INTERVAL_US,
            audit_rows: DEFAULT_AUDIT_ROWS,
            audit_interval_us: DEFAULT_AUDIT_INTERVAL_US,
            max_wall_ms: 0,
            max_write_bytes: DEFAULT_MAX_WRITE_BYTES,
            max_client_ops: DEFAULT_MAX_CLIENT_OPS,
            max_evidence_bytes: DEFAULT_MAX_EVIDENCE_BYTES,
            cache_bytes: DEFAULT_CACHE_BYTES,
            seed: DEFAULT_SEED,
            repeats: DEFAULT_REPEATS,
            base: PathBuf::from(DEFAULT_BASE),
            cleanup: false,
            evidence: true,
            pretty: false,
            write_diagnostic: false,
            sync_load_diagnostic: false,
        };
        let mut wall: Option<u64> = None;
        let mut index = 0;
        while index < argv.len() {
            let arg = &argv[index];
            match arg.as_str() {
                "--cleanup" => options.cleanup = true,
                "--no-evidence" => options.evidence = false,
                "--pretty" => options.pretty = true,
                "--write-diagnostic" => options.write_diagnostic = true,
                "--sync-load-diagnostic" => options.sync_load_diagnostic = true,
                "--initial-transactions" => {
                    options.initial_transactions = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--payload-bytes" => {
                    options.payload_bytes = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--entities" => options.entities = parse_value(take(argv, &mut index, arg)?, arg)?,
                "--paced-cycles" => {
                    options.cycles = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--paced-interval-us" => {
                    options.paced_interval_us = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--audit-rows" => {
                    options.audit_rows = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--audit-interval-us" => {
                    options.audit_interval_us = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--max-wall-ms" => wall = Some(parse_value(take(argv, &mut index, arg)?, arg)?),
                "--max-write-bytes" => {
                    options.max_write_bytes = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--max-client-ops" => {
                    options.max_client_ops = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--max-evidence-bytes" => {
                    options.max_evidence_bytes = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--cache-bytes" => {
                    options.cache_bytes = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--seed" => options.seed = parse_seed(take(argv, &mut index, arg)?)?,
                "--repeats" => options.repeats = parse_value(take(argv, &mut index, arg)?, arg)?,
                "--base" => options.base = PathBuf::from(take(argv, &mut index, arg)?),
                other => return Err(format!("unknown option {other:?}; use --help")),
            }
            index += 1;
        }
        options.max_wall_ms = wall.unwrap_or_else(|| options.derived_wall_ms());
        options.validate()?;
        Ok(options)
    }

    fn validate(&self) -> Result<()> {
        if self.write_diagnostic && self.sync_load_diagnostic {
            return Err(
                "--write-diagnostic and --sync-load-diagnostic are mutually exclusive".into(),
            );
        }
        if !(1..=16_384).contains(&self.initial_transactions) {
            return Err("--initial-transactions must be in 1..=16384".into());
        }
        if !(1..=100_000).contains(&self.paced_interval_us)
            || !(1..=1_000_000).contains(&self.audit_interval_us)
        {
            return Err("intervals must be in 1..=1000000 microseconds".into());
        }
        if !(1..=256).contains(&self.audit_rows) {
            return Err("--audit-rows must be in 1..=256".into());
        }
        if !(1_000..=3_600_000).contains(&self.max_wall_ms) {
            return Err("--max-wall-ms must be in 1000..=3600000".into());
        }
        if !(1..=20).contains(&self.repeats) {
            return Err("--repeats must be in 1..=20".into());
        }
        if self.max_evidence_bytes > HARD_EVIDENCE_BYTES {
            return Err("--max-evidence-bytes must be at most 256 MiB".into());
        }
        if !(1024 * 1024..=256 * 1024 * 1024).contains(&self.cache_bytes) {
            return Err("--cache-bytes must be in 1 MiB..=256 MiB".into());
        }
        if self.max_client_ops < self.offered_ops() {
            return Err(format!(
                "--max-client-ops must cover the {} offered client operations",
                self.offered_ops()
            ));
        }
        if self.max_client_ops > 10_000_000 {
            return Err("--max-client-ops must be at most 10000000".into());
        }
        let planned_write_bytes = self.cycles.saturating_mul(self.payload_bytes as u64);
        if self.max_write_bytes < planned_write_bytes {
            return Err(format!(
                "--max-write-bytes must cover the {planned_write_bytes} planned window payload bytes"
            ));
        }
        if self.max_write_bytes > 1024 * 1024 * 1024 {
            return Err("--max-write-bytes must be at most 1 GiB".into());
        }
        self.fixture()?;
        let peak = self.estimated_peak_bytes();
        if peak > HARD_PEAK_BYTES {
            return Err(format!(
                "estimated peak {peak} bytes exceeds the {HARD_PEAK_BYTES} byte study budget; lower the history, cache or evidence bound"
            ));
        }
        if self.sync_load_diagnostic {
            let peak_with_sidecar = peak.saturating_add(SYNC_LOAD_FILE_BYTES);
            if peak_with_sidecar > HARD_PEAK_BYTES {
                return Err(format!(
                    "estimated peak {peak_with_sidecar} bytes with the {} byte sync-load sidecar exceeds the {HARD_PEAK_BYTES} byte study budget",
                    SYNC_LOAD_FILE_BYTES
                ));
            }
        }
        if self.cycles * 4 > self.max_client_ops {
            return Err("the client operation cap cannot cover the declared plan".into());
        }
        if self.offered_ops() > super::stats::DEFAULT_SAMPLE_CAP as u64 {
            return Err(format!(
                "{} offered operations exceed the {} uncapped in-memory sample budget",
                self.offered_ops(),
                super::stats::DEFAULT_SAMPLE_CAP
            ));
        }
        Ok(())
    }

    pub fn fixture(&self) -> Result<Fixture> {
        Fixture::new(
            self.initial_transactions,
            self.payload_bytes,
            self.entities,
            self.cycles,
            self.seed,
        )
    }

    pub fn offered_ops(&self) -> u64 {
        self.cycles.saturating_mul(super::OPS_PER_CYCLE)
    }

    pub fn window_span_ns(&self) -> u64 {
        self.offered_ops()
            .saturating_mul(self.paced_interval_us)
            .saturating_mul(1_000)
    }

    /// Plan span plus seed/oracle allowances and a safety margin. The result is
    /// applied separately to seeding, the foreground window and the oracle.
    pub fn derived_wall_ms(&self) -> u64 {
        let seed_ms = self.initial_transactions.saturating_mul(12);
        let plan_ms = self.window_span_ns() / 1_000_000;
        let oracle_ms = self
            .initial_transactions
            .saturating_mul(3)
            .saturating_add(5_000);
        seed_ms
            .saturating_add(plan_ms.saturating_mul(2))
            .saturating_add(oracle_ms)
            .saturating_add(30_000)
            .clamp(30_000, 3_600_000)
    }

    pub fn estimated_peak_bytes(&self) -> u64 {
        self.initial_transactions
            .saturating_mul(self.payload_bytes as u64)
            .saturating_mul(3)
            .saturating_add(self.cache_bytes as u64)
            .saturating_add(64 * 1024 * 1024)
    }
}

fn take<'a>(argv: &'a [String], index: &mut usize, flag: &str) -> Result<&'a str> {
    *index += 1;
    argv.get(*index)
        .map(String::as_str)
        .ok_or_else(|| format!("{flag} requires a value"))
}

fn parse_value<T: std::str::FromStr>(raw: &str, flag: &str) -> Result<T> {
    raw.parse::<T>()
        .map_err(|_| format!("{flag}: invalid value {raw:?}"))
}

fn parse_seed(raw: &str) -> Result<u64> {
    if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).map_err(|_| format!("--seed: invalid hex value {raw:?}"))
    } else {
        raw.parse::<u64>()
            .map_err(|_| format!("--seed: invalid value {raw:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_fixed_and_validated() {
        let options = Options::parse(&[]).unwrap();
        assert_eq!(options.initial_transactions, 256);
        assert_eq!(options.payload_bytes, 32 * 1024);
        assert_eq!(options.cycles, 192);
        assert_eq!(options.offered_ops(), 768);
        assert_eq!(options.repeats, 4);
        assert!(options.evidence);
        assert!(!options.cleanup);
        assert!(!options.write_diagnostic);
        assert!(!options.sync_load_diagnostic);
        assert!(options.max_wall_ms >= options.window_span_ns() / 1_000_000);
        assert!(
            options.offered_ops() <= super::super::stats::DEFAULT_SAMPLE_CAP as u64,
            "the default plan must fit the uncapped sample series"
        );
        assert!(Options::parse(&["--repeats".into(), "0".into()]).is_err());
        assert!(Options::parse(&["--wat".into()]).is_err());
        assert!(Options::parse(&["--paced-cycles".into(), "0".into()]).is_err());
    }

    #[test]
    fn tiny_geometry_is_accepted_and_seed_hex_parses() {
        let options = Options::parse(&[
            "--initial-transactions".into(),
            "4".into(),
            "--payload-bytes".into(),
            "1024".into(),
            "--entities".into(),
            "2".into(),
            "--paced-cycles".into(),
            "6".into(),
            "--audit-rows".into(),
            "2".into(),
            "--paced-interval-us".into(),
            "2000".into(),
            "--audit-interval-us".into(),
            "1000".into(),
            "--repeats".into(),
            "1".into(),
            "--seed".into(),
            "0x10".into(),
        ])
        .unwrap();
        assert_eq!(options.seed, 16);
        assert_eq!(options.offered_ops(), 24);
        assert_eq!(options.max_wall_ms, options.derived_wall_ms());
    }

    #[test]
    fn write_diagnostic_flag_is_opt_in() {
        let options = Options::parse(&["--write-diagnostic".into()]).unwrap();
        assert!(options.write_diagnostic);
        assert_eq!(options.repeats, 4);
        assert_eq!(options.offered_ops(), 768);
    }

    #[test]
    fn a04_observer_geometry_is_accepted() {
        let argv: Vec<String> = [
            "--initial-transactions",
            "2048",
            "--payload-bytes",
            "32768",
            "--entities",
            "32",
            "--paced-cycles",
            "1024",
            "--paced-interval-us",
            "4000",
            "--audit-rows",
            "32",
            "--audit-interval-us",
            "8000",
            "--repeats",
            "4",
            "--max-evidence-bytes",
            "16777216",
        ]
        .iter()
        .map(|value| value.to_string())
        .collect();
        let options = Options::parse(&argv).unwrap();
        assert_eq!(options.initial_transactions, 2048);
        assert_eq!(options.cycles, 1024);
        assert_eq!(options.offered_ops(), 4096);
        assert_eq!(options.repeats, 4);
        assert_eq!(options.max_evidence_bytes, 16 * 1024 * 1024);
        assert_eq!(options.fixture().unwrap().initial_bytes(), 64 * 1024 * 1024);
        assert!(options.estimated_peak_bytes() <= HARD_PEAK_BYTES);
        assert!(options.max_wall_ms <= 3_600_000);
    }

    #[test]
    fn a04_write_diagnostic_geometry_is_accepted() {
        let argv: Vec<String> = [
            "--write-diagnostic",
            "--initial-transactions",
            "2048",
            "--payload-bytes",
            "32768",
            "--entities",
            "32",
            "--paced-cycles",
            "1024",
            "--paced-interval-us",
            "4000",
            "--audit-rows",
            "32",
            "--audit-interval-us",
            "8000",
            "--repeats",
            "3",
            "--max-evidence-bytes",
            "16777216",
            "--max-wall-ms",
            "98488",
        ]
        .iter()
        .map(|value| value.to_string())
        .collect();
        let options = Options::parse(&argv).unwrap();
        assert!(options.write_diagnostic);
        assert_eq!(options.initial_transactions, 2048);
        assert_eq!(options.cycles, 1024);
        assert_eq!(options.offered_ops(), 4096);
        assert_eq!(options.repeats, 3);
        assert_eq!(options.max_wall_ms, 98_488);
        assert_eq!(options.max_evidence_bytes, 16 * 1024 * 1024);
    }

    #[test]
    fn sync_load_flag_is_opt_in_and_mutually_exclusive() {
        let options = Options::parse(&["--sync-load-diagnostic".into()]).unwrap();
        assert!(options.sync_load_diagnostic);
        assert!(!options.write_diagnostic);
        let error = Options::parse(&["--sync-load-diagnostic".into(), "--write-diagnostic".into()])
            .err()
            .expect("mutually exclusive");
        assert!(error.contains("mutually exclusive"), "{error}");
    }

    #[test]
    fn a04_sync_load_geometry_is_accepted() {
        let argv: Vec<String> = [
            "--sync-load-diagnostic",
            "--initial-transactions",
            "2048",
            "--payload-bytes",
            "32768",
            "--entities",
            "32",
            "--paced-cycles",
            "1024",
            "--paced-interval-us",
            "4000",
            "--audit-rows",
            "32",
            "--audit-interval-us",
            "8000",
            "--repeats",
            "4",
            "--max-evidence-bytes",
            "16777216",
            "--max-wall-ms",
            "98488",
        ]
        .iter()
        .map(|value| value.to_string())
        .collect();
        let options = Options::parse(&argv).unwrap();
        assert!(options.sync_load_diagnostic);
        assert_eq!(options.initial_transactions, 2048);
        assert_eq!(options.cycles, 1024);
        assert_eq!(options.offered_ops(), 4096);
        assert_eq!(options.window_span_ns(), 16_384_000_000);
        assert_eq!(options.repeats, 4);
        assert_eq!(options.max_wall_ms, 98_488);
        assert!(
            options
                .estimated_peak_bytes()
                .saturating_add(SYNC_LOAD_FILE_BYTES)
                <= HARD_PEAK_BYTES
        );
    }

    #[test]
    fn impossible_caps_are_refused_before_work() {
        assert!(
            Options::parse(&[
                "--entities".into(),
                "8".into(),
                "--initial-transactions".into(),
                "4".into()
            ])
            .is_err()
        );
        assert!(Options::parse(&["--max-client-ops".into(), "10".into()]).is_err());
        assert!(Options::parse(&["--max-write-bytes".into(), "1024".into()]).is_err());
        assert!(Options::parse(&["--paced-interval-us".into(), "0".into()]).is_err());
    }
}
