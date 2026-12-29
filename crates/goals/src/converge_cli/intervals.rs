use super::{Cli, GoalError, Value, required};
use qoredb_goals::tournament::protection::intervals;
use rustix::fs::OFlags;
use std::{
    fs::{File, Metadata, OpenOptions},
    io::{BufReader, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

fn stamp(m: &Metadata) -> (u64, u64, u64, i64, i64) {
    (m.dev(), m.ino(), m.len(), m.ctime(), m.ctime_nsec())
}

fn read<T>(
    path: &str,
    max: u64,
    f: impl FnOnce(&File) -> Result<T, GoalError>,
) -> Result<T, GoalError> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.nlink() != 1 || !(1..=max).contains(&meta.len()) {
        return Err(GoalError::Invalid(
            "invalid interval input type, link count or size".into(),
        ));
    }
    let value = f(&file)?;
    if stamp(&meta) != stamp(&file.metadata()?)
        || stamp(&meta) != stamp(&Path::new(path).symlink_metadata()?)
    {
        return Err(GoalError::Invalid(
            "interval input changed during replay".into(),
        ));
    }
    Ok(value)
}

pub(super) fn run(cli: &Cli) -> Result<Value, GoalError> {
    let inv = required(cli, "inventory")?;
    let inv_pin = required(cli, "inventory-sha256")?;
    let trace = required(cli, "trace")?;
    let trace_pin = required(cli, "trace-sha256")?;
    read(inv, 65536, |file| {
        let mut bytes = Vec::new();
        file.take(65537).read_to_end(&mut bytes)?;
        read(trace, intervals::MAX_TRACE, |raw| {
            intervals::verify(&bytes, inv_pin, BufReader::new(raw), trace_pin)
        })
    })
}
