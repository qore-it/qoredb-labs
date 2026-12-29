use qoredb_goals::GoalError;
use serde::de::DeserializeOwned;
use std::{fs::File, io::Read};

pub(super) fn read_checked<T>(
    path: impl AsRef<std::path::Path>,
    max: u64,
    label: &str,
    f: impl FnOnce(&File) -> Result<T, GoalError>,
) -> Result<T, GoalError> {
    use rustix::fs::OFlags;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let path = path.as_ref();
    let file = File::options()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.nlink() != 1 || !(1..=max).contains(&meta.len()) {
        return Err(GoalError::Invalid(format!(
            "invalid {label} input type, link count or size"
        )));
    }
    let value = f(&file)?;
    let stamp = |m: &std::fs::Metadata| (m.dev(), m.ino(), m.len(), m.ctime(), m.ctime_nsec());
    if stamp(&meta) != stamp(&file.metadata()?) || stamp(&meta) != stamp(&path.symlink_metadata()?)
    {
        return Err(GoalError::Invalid(format!(
            "{label} input changed during replay"
        )));
    }
    Ok(value)
}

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
