use qoredb_goals::GoalError;
use serde::de::DeserializeOwned;
use std::{fs::File, io::Read};

pub(super) fn open_existing_archive(cli: &crate::Cli) -> Result<qoredb_goals::Archive, GoalError> {
    let path = std::path::Path::new(required(cli, "archive")?);
    if !path.join("runs").is_dir() {
        return Err(GoalError::NotFound(
            "no existing archive at the supplied path".into(),
        ));
    }
    qoredb_goals::Archive::open(path)
}

pub(super) fn required<'a>(cli: &'a crate::Cli, name: &str) -> Result<&'a str, GoalError> {
    cli.flags
        .get(name)
        .map(String::as_str)
        .ok_or_else(|| GoalError::Invalid(format!("missing required --{name}")))
}

pub(super) fn read_json<T: DeserializeOwned>(path: &str) -> Result<T, GoalError> {
    serde_json::from_slice(&read_bytes(path)?)
        .map_err(|error| GoalError::Invalid(format!("{path}: {error}")))
}

pub(super) fn read_bytes(path: &str) -> Result<Vec<u8>, GoalError> {
    const MAX_RECORD_BYTES: u64 = 4 * 1024 * 1024;
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_RECORD_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err(GoalError::Invalid(format!("{path}: record exceeds 4 MiB")));
    }
    Ok(bytes)
}

pub(super) fn print_json<T: serde::Serialize>(value: &T) -> Result<(), GoalError> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}
