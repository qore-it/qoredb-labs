use std::path::{Path, PathBuf};
use std::time::Duration;

use qoredb_goals::GoalError;
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::registry::Source;

use crate::check_store::process;

mod inventory;
mod manifest;

use inventory::{Entry, digest as inventory_digest, parse_inventory};
use manifest::{certifies_cli, certifies_engine, parse_workspace_manifest};

const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_FILES: usize = 200_000;
const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;
const LOG_TEMPLATE: &str = r#"commit_id ++ " " ++ if(conflict, "conflict", "ok") ++ "\n""#;
const LIST_TEMPLATE: &str = r#"path ++ "\t" ++ file_type ++ "\t" ++ if(executable, "1", "0") ++ "\t" ++ normal_value ++ "\0""#;
const REQUIRED_FILES: [&str; 5] = [
    "Cargo.toml",
    "Cargo.lock",
    "docs/verification.md",
    "crates/cli/Cargo.toml",
    "crates/engine/Cargo.toml",
];

pub(super) fn inspect(repo: &Path, revision: &str) -> Result<Source, GoalError> {
    validate_revision(revision)?;
    let root = resolve_repo_root(repo)?;
    let root = root
        .to_str()
        .ok_or_else(|| GoalError::Invalid("repository root is not UTF-8".into()))?;
    let jj = resolve_jj()?;

    let args = jj_args(
        root,
        &["log", "-r", revision, "--no-graph", "-T", LOG_TEMPLATE],
    );
    let raw = process::run(&jj, &args, TIMEOUT, 0)?;
    if raw.stdout == format!("{revision} conflict\n") {
        return Err(GoalError::Invalid(format!(
            "revision {revision} has unresolved conflicts"
        )));
    }
    if raw.stdout != format!("{revision} ok\n") {
        return Err(GoalError::Invalid(format!(
            "revision {revision} did not resolve to one exact conflict-free commit"
        )));
    }

    let args = jj_args(root, &["file", "list", "-r", revision, "-T", LIST_TEMPLATE]);
    let raw = process::run(&jj, &args, TIMEOUT, 0)?;
    let entries: Vec<Entry> = parse_inventory(&raw.stdout)?;
    for required in REQUIRED_FILES {
        if entries
            .binary_search_by(|entry| entry.path.as_str().cmp(required))
            .is_err()
        {
            return Err(GoalError::Invalid(format!(
                "required product source file missing: {required}"
            )));
        }
    }
    let tree_sha256 = inventory_digest(&entries);
    let files = u64::try_from(entries.len())
        .map_err(|_| GoalError::Invalid("file count overflow".into()))?;

    let manifest = show_file(&jj, root, revision, "Cargo.toml")?;
    let lock = show_file(&jj, root, revision, "Cargo.lock")?;
    let verification = show_file(&jj, root, revision, "docs/verification.md")?;
    let cli = show_file(&jj, root, revision, "crates/cli/Cargo.toml")?;
    let engine = show_file(&jj, root, revision, "crates/engine/Cargo.toml")?;

    let version = parse_workspace_manifest(&manifest)?;
    certifies_cli(&cli)?;
    certifies_engine(&engine)?;

    Ok(Source {
        revision: revision.to_string(),
        version,
        tree_sha256,
        lock_sha256: sha256_hex(lock.as_bytes()),
        manifest_sha256: sha256_hex(manifest.as_bytes()),
        verification_sha256: sha256_hex(verification.as_bytes()),
        files,
    })
}

fn jj_args(root: &str, tail: &[&str]) -> Vec<String> {
    let mut args: Vec<String> = [
        "--ignore-working-copy",
        "--no-pager",
        "--color",
        "never",
        "-R",
        root,
    ]
    .iter()
    .map(|value| (*value).to_string())
    .collect();
    args.extend(tail.iter().map(|value| (*value).to_string()));
    args
}

fn resolve_jj() -> Result<PathBuf, GoalError> {
    let paths = std::env::var_os("PATH")
        .ok_or_else(|| GoalError::NotFound("PATH is not set; cannot locate jj".into()))?;
    for directory in std::env::split_paths(&paths) {
        if !directory.is_absolute() {
            continue;
        }
        let candidate = directory.join("jj");
        let Ok(metadata) = std::fs::metadata(&candidate) else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o111 == 0 {
                continue;
            }
        }
        let canonical = candidate.canonicalize()?;
        if std::fs::metadata(&canonical)?.is_file() {
            return Ok(canonical);
        }
    }
    Err(GoalError::NotFound(
        "jj executable not found in trusted PATH".into(),
    ))
}

fn resolve_repo_root(repo: &Path) -> Result<PathBuf, GoalError> {
    if repo.as_os_str().is_empty() {
        return Err(GoalError::Invalid(
            "repository path must be an explicit directory".into(),
        ));
    }
    let root = repo
        .canonicalize()
        .map_err(|error| GoalError::Invalid(format!("repository path: {error}")))?;
    if !std::fs::metadata(&root)?.is_dir() {
        return Err(GoalError::Invalid(
            "repository path is not a directory".into(),
        ));
    }
    let jj_dir = root.join(".jj");
    if !jj_dir.is_dir() || !jj_dir.join("repo").exists() {
        return Err(GoalError::Invalid(
            "repository path is not a jj working-directory root".into(),
        ));
    }
    Ok(root)
}

fn show_file(jj: &Path, root: &str, revision: &str, path: &str) -> Result<String, GoalError> {
    let args = jj_args(
        root,
        &["file", "show", "-r", revision, &format!("root-file:{path}")],
    );
    let raw = process::run(jj, &args, TIMEOUT, 0)?;
    if raw.stdout.len() > MAX_FILE_BYTES {
        return Err(GoalError::Invalid(format!(
            "source file exceeds {MAX_FILE_BYTES} bytes: {path}"
        )));
    }
    Ok(raw.stdout)
}

fn validate_revision(revision: &str) -> Result<(), GoalError> {
    if !is_lower_hex(revision, 40) {
        return Err(GoalError::Invalid(
            "revision must be a full lowercase 40-hex commit id".into(),
        ));
    }
    if revision.bytes().all(|byte| byte == b'0') {
        return Err(GoalError::Invalid(
            "revision must not be the root commit".into(),
        ));
    }
    Ok(())
}

pub(super) fn is_lower_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests;
