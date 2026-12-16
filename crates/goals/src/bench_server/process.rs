//! Bounded subprocess, private socket directory and store-artifact helpers.
//! No shell, no PATH lookup and no inherited pipes.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

mod service;
mod socket;
pub use service::{
    ExtentBinding, INIT_TIMEOUT, MirrorBinding, PackingBinding, PlacementBinding, ProofBinding,
    RECOVER_TIMEOUT, SHUTDOWN_TIMEOUT, Service, ServiceOptions,
};
pub use socket::SocketDir;

use crate::check_store::process::{self, sha256_file};
use qoredb_goals::GoalError;

pub struct Binary {
    path: PathBuf,
    sha256: String,
    bytes: u64,
}

impl Binary {
    pub fn trust(raw: &str) -> Result<Self, GoalError> {
        let (path, expected) = process::trusted_binary(raw)?;
        let (sha256, bytes) = sha256_file(&path)?;
        if expected != bytes {
            return Err(GoalError::Invalid("binary changed during hashing".into()));
        }
        Ok(Self {
            path,
            sha256,
            bytes,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn artifact(&self) -> super::report::Artifact {
        super::report::Artifact {
            path: self.path.display().to_string(),
            sha256: self.sha256.clone(),
            bytes: self.bytes,
        }
    }

    pub fn verify(&self) -> Result<(), GoalError> {
        let (sha256, bytes) = sha256_file(&self.path)?;
        if sha256 != self.sha256 || bytes != self.bytes {
            return Err(GoalError::Invalid(
                "--bin changed while the benchmark was running".into(),
            ));
        }
        Ok(())
    }
}

/// One bounded direct exec. Stderr is only reported on failure.
pub fn run_json(
    binary: &Path,
    args: &[OsString],
    timeout: Duration,
) -> Result<(serde_json::Value, Duration), GoalError> {
    let started = Instant::now();
    let args = args
        .iter()
        .map(|s| {
            s.to_str()
                .map(str::to_owned)
                .ok_or_else(|| GoalError::Invalid("non-UTF8 argument".into()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let result = process::run(binary, &args, timeout, 0)?;
    Ok((serde_json::from_str(&result.stdout)?, started.elapsed()))
}

pub fn tree_bytes(root: &Path) -> Result<u64, GoalError> {
    let mut total = 0u64;
    let mut entries = 0usize;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            entries += 1;
            if entries > 200_000 {
                return Err(GoalError::Invalid(
                    "store tree exceeds 200,000 entries".into(),
                ));
            }
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                stack.push(entry.path());
            } else if kind.is_file() {
                total = total.saturating_add(entry.metadata()?.len());
            }
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests;
