//! Study options and strict argument parsing.

use std::path::PathBuf;

use super::Result;
use super::fixture::Fixture;

pub const DEFAULT_BASE: &str = "/tmp/opencode";
pub const DEFAULT_INITIAL_MIB: u64 = 8;
pub const DEFAULT_INITIAL_BATCHES: u64 = 512;
pub const DEFAULT_ENTITIES: usize = 32;
pub const DEFAULT_WRITE_BYTES: usize = 512;
pub const DEFAULT_PACED_CYCLES: u64 = 192;
pub const DEFAULT_BURST_CYCLES: u64 = 24;
pub const DEFAULT_PACED_INTERVAL_US: u64 = 10_000;
pub const DEFAULT_BURST_INTERVAL_US: u64 = 50;
pub const DEFAULT_MAX_BACKLOG: usize = 64;
pub const DEFAULT_MAX_WALL_MS: u64 = 120_000;
pub const DEFAULT_MAX_WRITE_BYTES: u64 = 64 * 1024 * 1024;
pub const DEFAULT_MAX_EVIDENCE_BYTES: u64 = 16 * 1024 * 1024;
pub const DEFAULT_CACHE_BYTES: usize = 64 * 1024 * 1024;
pub const DEFAULT_SEED: u64 = 0x4D53_3031_2026_1211;
pub const DEFAULT_REPEATS: u32 = 1;
pub const HARD_PEAK_BYTES: u64 = 512 * 1024 * 1024;
pub const HARD_EVIDENCE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

pub const ROOT_BUDGET_NOTE: &str = "measured cell roots are removed as each cell completes; evidence files are bounded per cell and the workspace is removed only by --cleanup. Peak disk is bounded by one cell's root plus retained evidence.";

#[derive(Clone)]
pub struct Options {
    pub initial_mib: u64,
    pub initial_batches: u64,
    pub entities: usize,
    pub write_bytes: usize,
    pub paced_cycles: u64,
    pub burst_cycles: u64,
    pub paced_interval_us: u64,
    pub burst_interval_us: u64,
    pub max_backlog: usize,
    pub max_wall_ms: u64,
    pub max_write_bytes: u64,
    pub max_evidence_bytes: u64,
    pub cache_bytes: usize,
    pub seed: u64,
    pub repeats: u32,
    pub base: PathBuf,
    pub cleanup: bool,
    pub evidence: bool,
    pub pretty: bool,
}

impl Options {
    pub fn parse(argv: &[String]) -> Result<Self> {
        let mut options = Self {
            initial_mib: DEFAULT_INITIAL_MIB,
            initial_batches: DEFAULT_INITIAL_BATCHES,
            entities: DEFAULT_ENTITIES,
            write_bytes: DEFAULT_WRITE_BYTES,
            paced_cycles: DEFAULT_PACED_CYCLES,
            burst_cycles: DEFAULT_BURST_CYCLES,
            paced_interval_us: DEFAULT_PACED_INTERVAL_US,
            burst_interval_us: DEFAULT_BURST_INTERVAL_US,
            max_backlog: DEFAULT_MAX_BACKLOG,
            max_wall_ms: DEFAULT_MAX_WALL_MS,
            max_write_bytes: DEFAULT_MAX_WRITE_BYTES,
            max_evidence_bytes: DEFAULT_MAX_EVIDENCE_BYTES,
            cache_bytes: DEFAULT_CACHE_BYTES,
            seed: DEFAULT_SEED,
            repeats: DEFAULT_REPEATS,
            base: PathBuf::from(DEFAULT_BASE),
            cleanup: false,
            evidence: true,
            pretty: false,
        };
        let mut index = 0;
        while index < argv.len() {
            let arg = &argv[index];
            match arg.as_str() {
                "--cleanup" => options.cleanup = true,
                "--no-evidence" => options.evidence = false,
                "--pretty" => options.pretty = true,
                "--initial-mib" => {
                    options.initial_mib = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--initial-batches" => {
                    options.initial_batches = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--entities" => options.entities = parse_value(take(argv, &mut index, arg)?, arg)?,
                "--write-bytes" => {
                    options.write_bytes = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--paced-cycles" => {
                    options.paced_cycles = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--burst-cycles" => {
                    options.burst_cycles = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--paced-interval-us" => {
                    options.paced_interval_us = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--burst-interval-us" => {
                    options.burst_interval_us = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--max-backlog" => {
                    options.max_backlog = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--max-wall-ms" => {
                    options.max_wall_ms = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                "--max-write-bytes" => {
                    options.max_write_bytes = parse_value(take(argv, &mut index, arg)?, arg)?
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
        options.validate()?;
        Ok(options)
    }

    fn validate(&self) -> Result<()> {
        if !(1..=128).contains(&self.initial_mib) {
            return Err("--initial-mib must be in 1..=128".into());
        }
        if !(1..=4096).contains(&self.initial_batches) {
            return Err("--initial-batches must be in 1..=4096".into());
        }
        if !(1..=100_000).contains(&self.paced_cycles) {
            return Err("--paced-cycles must be in 1..=100000".into());
        }
        if self.burst_cycles > 10_000 {
            return Err("--burst-cycles must be in 0..=10000".into());
        }
        if !(10..=1_000_000).contains(&self.paced_interval_us)
            || !(10..=1_000_000).contains(&self.burst_interval_us)
        {
            return Err("interval microseconds must be in 10..=1000000".into());
        }
        if !(1..=1_000_000).contains(&self.max_backlog) {
            return Err("--max-backlog must be in 1..=1000000".into());
        }
        if !(1_000..=3_600_000).contains(&self.max_wall_ms) {
            return Err("--max-wall-ms must be in 1000..=3600000".into());
        }
        if !(1..=20).contains(&self.repeats) {
            return Err("--repeats must be in 1..=20".into());
        }
        if self.max_evidence_bytes > 256 * 1024 * 1024 {
            return Err("--max-evidence-bytes must be at most 256 MiB".into());
        }
        if !(1024 * 1024..=256 * 1024 * 1024).contains(&self.cache_bytes) {
            return Err("--cache-bytes must be in 1 MiB..=256 MiB".into());
        }
        if self.max_write_bytes == 0 {
            return Err("--max-write-bytes must be positive".into());
        }
        if self.paced_cycles == 0 {
            return Err("at least one paced cycle is required".into());
        }
        self.fixture()?;
        let peak = self
            .initial_mib
            .saturating_mul(3 * 1024 * 1024)
            .saturating_add(self.cache_bytes as u64)
            .saturating_add(64 * 1024 * 1024);
        if peak > HARD_PEAK_BYTES {
            return Err(format!(
                "estimated peak {peak} bytes exceeds the {} byte study budget; lower --initial-mib or --cache-bytes",
                HARD_PEAK_BYTES
            ));
        }
        let evidence = 4u64
            .saturating_mul(u64::from(self.repeats))
            .saturating_mul(self.max_evidence_bytes);
        if evidence > HARD_EVIDENCE_BYTES {
            return Err(format!(
                "estimated evidence volume {evidence} exceeds the {HARD_EVIDENCE_BYTES} byte budget"
            ));
        }
        Ok(())
    }

    pub fn fixture(&self) -> Result<Fixture> {
        Fixture::new(
            self.initial_mib
                .checked_mul(1024 * 1024)
                .ok_or_else(|| "initial size overflows u64".to_string())?,
            self.initial_batches,
            self.entities,
            self.write_bytes,
            self.seed,
        )
    }

    pub fn total_cycles(&self) -> u64 {
        self.paced_cycles.saturating_add(self.burst_cycles)
    }

    pub fn planned_ops(&self) -> u64 {
        self.total_cycles().saturating_mul(6)
    }

    pub fn estimated_peak_bytes(&self) -> u64 {
        self.initial_mib
            .saturating_mul(3 * 1024 * 1024)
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
        assert_eq!(options.initial_mib, DEFAULT_INITIAL_MIB);
        assert_eq!(options.entities, DEFAULT_ENTITIES);
        assert_eq!(options.paced_cycles, DEFAULT_PACED_CYCLES);
        assert_eq!(options.burst_cycles, DEFAULT_BURST_CYCLES);
        assert!(options.evidence);
        assert!(!options.cleanup);
        assert!(Options::parse(&["--repeats".into(), "0".into()]).is_err());
        assert!(Options::parse(&["--seed".into(), "0x10".into()]).is_ok());
        assert_eq!(
            Options::parse(&["--seed".into(), "0x10".into()])
                .unwrap()
                .seed,
            16
        );
        assert!(Options::parse(&["--initial-mib".into(), "0".into()]).is_err());
        assert!(Options::parse(&["--wat".into()]).is_err());
    }

    #[test]
    fn invalid_geometry_is_refused_before_work() {
        let err = Options::parse(&[
            "--entities".into(),
            "4096".into(),
            "--initial-batches".into(),
            "8".into(),
        ])
        .err()
        .unwrap();
        assert!(err.contains("entities"), "{err}");
        assert!(Options::parse(&["--initial-batches".into(), "0".into()]).is_err());
    }

    #[test]
    fn peak_budget_refuses_a_large_cache_with_a_large_history() {
        let err = Options::parse(&[
            "--initial-mib".into(),
            "128".into(),
            "--cache-bytes".into(),
            "268435456".into(),
        ])
        .err()
        .unwrap();
        assert!(err.contains("peak"), "{err}");
    }
}
