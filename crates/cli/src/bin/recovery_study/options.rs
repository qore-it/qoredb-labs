//! Study options and strict argument parsing.

use std::path::PathBuf;

use super::Result;
use super::workload::{DEFAULT_BATCHES, DEFAULT_ENTITIES, DEFAULT_SEED, Spec};

const DEFAULT_BASE: &str = "/tmp/opencode";
const DEFAULT_HANDSHAKE_TIMEOUT_MS: u64 = 30_000;
pub const ROOT_BUDGET_BYTES: u64 = 10 * 1024 * 1024 * 1024;

pub struct Options {
    pub sizes_mib: Vec<u64>,
    pub batches: u64,
    pub entities: usize,
    pub seed: u64,
    pub repeats: u32,
    pub base: PathBuf,
    pub handshake_timeout_ms: u64,
    pub cleanup: bool,
    pub pretty: bool,
}

impl Options {
    pub fn parse(argv: &[String]) -> Result<Self> {
        let mut options = Self {
            sizes_mib: vec![1, 8, 64],
            batches: DEFAULT_BATCHES,
            entities: DEFAULT_ENTITIES,
            seed: DEFAULT_SEED,
            repeats: 1,
            base: PathBuf::from(DEFAULT_BASE),
            handshake_timeout_ms: DEFAULT_HANDSHAKE_TIMEOUT_MS,
            cleanup: false,
            pretty: false,
        };
        let mut index = 0;
        while index < argv.len() {
            let arg = &argv[index];
            match arg.as_str() {
                "--cleanup" => options.cleanup = true,
                "--pretty" => options.pretty = true,
                "--sizes" => options.sizes_mib = parse_sizes(take(argv, &mut index, arg)?)?,
                "--batches" => options.batches = parse_value(take(argv, &mut index, arg)?, arg)?,
                "--entities" => options.entities = parse_value(take(argv, &mut index, arg)?, arg)?,
                "--seed" => options.seed = parse_value(take(argv, &mut index, arg)?, arg)?,
                "--repeats" => options.repeats = parse_value(take(argv, &mut index, arg)?, arg)?,
                "--base" => options.base = PathBuf::from(take(argv, &mut index, arg)?),
                "--handshake-timeout-ms" => {
                    options.handshake_timeout_ms = parse_value(take(argv, &mut index, arg)?, arg)?
                }
                other => return Err(format!("unknown option {other:?}; use --help")),
            }
            index += 1;
        }
        if options.sizes_mib.is_empty() {
            return Err("--sizes must list at least one MiB size".into());
        }
        if options.repeats == 0 || options.repeats > 100 {
            return Err("--repeats must be in 1..=100".into());
        }
        if !(1_000..=600_000).contains(&options.handshake_timeout_ms) {
            return Err("--handshake-timeout-ms must be in 1000..=600000".into());
        }
        let mut total = 0u64;
        for mib in &options.sizes_mib {
            let spec = Spec::from_mib(*mib, options.batches, options.entities, options.seed)?;
            total = total
                .checked_add(spec.logical_bytes)
                .ok_or_else(|| "size total overflows u64".to_string())?;
        }
        let estimated = total
            .saturating_mul(u64::from(options.repeats))
            .saturating_mul(6)
            .saturating_mul(5)
            / 4;
        if estimated > ROOT_BUDGET_BYTES {
            return Err(format!(
                "estimated retained root bytes {estimated} exceed the {ROOT_BUDGET_BYTES} byte study budget; reduce --sizes/--repeats or pass fewer roots"
            ));
        }
        Ok(options)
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

fn parse_sizes(raw: &str) -> Result<Vec<u64>> {
    let mut sizes = Vec::new();
    for part in raw.split(',') {
        let mib = part
            .trim()
            .parse::<u64>()
            .map_err(|_| format!("--sizes: invalid MiB value {part:?}"))?;
        if mib == 0 || mib > 1024 {
            return Err("--sizes values must be in 1..=1024 MiB".into());
        }
        if !sizes.contains(&mib) {
            sizes.push(mib);
        }
    }
    Ok(sizes)
}
