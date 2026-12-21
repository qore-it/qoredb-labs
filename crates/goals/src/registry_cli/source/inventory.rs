use qoredb_goals::GoalError;

use super::{MAX_FILES, is_lower_hex, sha256_hex};

pub(super) struct Entry {
    pub(super) path: String,
    pub(super) executable: bool,
    pub(super) object_id: String,
}

pub(super) fn parse_inventory(text: &str) -> Result<Vec<Entry>, GoalError> {
    let body = text
        .strip_suffix('\0')
        .ok_or_else(|| GoalError::Invalid("file inventory is not NUL terminated".into()))?;
    if body.is_empty() {
        return Err(GoalError::Invalid("revision has no files".into()));
    }
    let mut entries = Vec::new();
    for line in body.split('\0') {
        let mut parts = line.split('\t');
        let path = parts
            .next()
            .ok_or_else(|| GoalError::Invalid("malformed file inventory row".into()))?;
        let kind = parts
            .next()
            .ok_or_else(|| GoalError::Invalid(format!("malformed file inventory row: {path:?}")))?;
        let mode = parts
            .next()
            .ok_or_else(|| GoalError::Invalid(format!("malformed file inventory row: {path:?}")))?;
        let object_id = parts
            .next()
            .ok_or_else(|| GoalError::Invalid(format!("malformed file inventory row: {path:?}")))?;
        if parts.next().is_some() {
            return Err(GoalError::Invalid(format!(
                "malformed file inventory row: {path:?}"
            )));
        }
        validate_path(path)?;
        if kind != "file" {
            return Err(GoalError::Invalid(format!(
                "unsupported source file type {kind}: {path}"
            )));
        }
        let executable = match mode {
            "0" => false,
            "1" => true,
            _ => {
                return Err(GoalError::Invalid(format!(
                    "unsupported executable mode {mode}: {path}"
                )));
            }
        };
        if !is_lower_hex(object_id, 40) || object_id.bytes().all(|byte| byte == b'0') {
            return Err(GoalError::Invalid(format!(
                "file object id is not a full lowercase 40-hex id: {path}"
            )));
        }
        entries.push(Entry {
            path: path.to_string(),
            executable,
            object_id: object_id.to_string(),
        });
        if entries.len() > MAX_FILES {
            return Err(GoalError::Invalid(format!(
                "source inventory exceeds {MAX_FILES} files"
            )));
        }
    }
    entries.sort_by(|left, right| left.path.cmp(&right.path));
    for pair in entries.windows(2) {
        if pair[0].path == pair[1].path {
            return Err(GoalError::Invalid(format!(
                "duplicate source path: {}",
                pair[0].path
            )));
        }
    }
    Ok(entries)
}

pub(super) fn digest(entries: &[Entry]) -> String {
    use std::fmt::Write as _;
    let mut canonical = String::new();
    for entry in entries {
        let mode = if entry.executable { '1' } else { '0' };
        let _ = writeln!(
            canonical,
            "{}\tfile\t{}\t{}",
            entry.path, mode, entry.object_id
        );
    }
    sha256_hex(canonical.as_bytes())
}

pub(super) fn validate_path(path: &str) -> Result<(), GoalError> {
    if path.is_empty() || path.len() > 4096 {
        return Err(GoalError::Invalid("unsafe or empty repository path".into()));
    }
    if path.starts_with('/') || path.ends_with('/') || path.contains('\\') {
        return Err(GoalError::Invalid(format!(
            "repository path is not a safe relative path: {path:?}"
        )));
    }
    if path.chars().any(char::is_control) {
        return Err(GoalError::Invalid(format!(
            "repository path contains control characters: {path:?}"
        )));
    }
    if path
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(GoalError::Invalid(format!(
            "repository path is not normalized: {path:?}"
        )));
    }
    Ok(())
}
