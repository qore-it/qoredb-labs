use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{Result, read_text};

const TRACE_FILE_CAP: u64 = 128 * 1024 * 1024;
const TRACE_CALL_CAP: usize = 262_144;

#[derive(Debug)]
pub struct SyncCall {
    pub start_ns: u64,
    pub end_ns: u64,
    pub success: bool,
}

pub fn load(paths: &[PathBuf]) -> Result<BTreeMap<PathBuf, Vec<SyncCall>>> {
    let mut by_authority = BTreeMap::<PathBuf, Vec<SyncCall>>::new();
    let mut count = 0;
    for path in paths {
        for (index, line) in read_text(path, TRACE_FILE_CAP)?.lines().enumerate() {
            if !line.contains("/store.qdb>") {
                continue;
            }
            let (authority, call) =
                parse(line).map_err(|err| format!("{}:{}: {err}", path.display(), index + 1))?;
            by_authority.entry(authority).or_default().push(call);
            count += 1;
            if count > TRACE_CALL_CAP {
                return Err("authority sync trace exceeds the call cap".into());
            }
        }
    }
    if by_authority.is_empty() {
        return Err("no traced authority sync calls".into());
    }
    for calls in by_authority.values_mut() {
        calls.sort_unstable_by_key(|call| call.start_ns);
        if calls
            .windows(2)
            .any(|pair| pair[0].end_ns > pair[1].start_ns)
        {
            return Err("overlapping sync calls on one authority".into());
        }
    }
    Ok(by_authority)
}

fn parse(line: &str) -> Result<(PathBuf, SyncCall)> {
    let (timestamp, body) = line
        .trim_start()
        .split_once(char::is_whitespace)
        .ok_or_else(|| "missing syscall timestamp".to_owned())?;
    let (kind, arguments) = body
        .trim_start()
        .split_once('(')
        .ok_or_else(|| "missing syscall arguments".to_owned())?;
    if !matches!(kind, "fdatasync" | "fsync") {
        return Err("unsupported trace entry for authority".into());
    }
    let (fd, annotated) = arguments
        .split_once('<')
        .ok_or_else(|| "missing authority fd path".to_owned())?;
    let (authority, tail) = annotated
        .split_once('>')
        .ok_or_else(|| "unterminated authority fd path".to_owned())?;
    if fd.parse::<u32>().is_err()
        || !Path::new(authority).is_absolute()
        || Path::new(authority)
            .file_name()
            .and_then(|name| name.to_str())
            != Some("store.qdb")
    {
        return Err("invalid authority fd annotation".into());
    }
    let (result, duration) = tail
        .rsplit_once('<')
        .ok_or_else(|| "missing completed sync duration".to_owned())?;
    let status = result
        .strip_prefix(')')
        .and_then(|tail| tail.trim_start().strip_prefix('='))
        .and_then(|value| value.split_ascii_whitespace().next())
        .and_then(|number| number.parse::<i32>().ok())
        .ok_or_else(|| "missing or invalid sync return status".to_owned())?;
    let duration = duration
        .strip_suffix('>')
        .ok_or_else(|| "unterminated sync duration".to_owned())?;
    let start_ns = decimal_nanos(timestamp)?;
    let end_ns = start_ns
        .checked_add(decimal_nanos(duration)?)
        .ok_or_else(|| "sync timestamp overflow".to_owned())?;
    Ok((
        PathBuf::from(authority),
        SyncCall {
            start_ns,
            end_ns,
            success: status == 0,
        },
    ))
}

fn decimal_nanos(text: &str) -> Result<u64> {
    let (seconds, fraction) = text
        .split_once('.')
        .ok_or_else(|| "expected a decimal timestamp".to_owned())?;
    if seconds.is_empty()
        || fraction.is_empty()
        || fraction.len() > 9
        || !seconds
            .bytes()
            .chain(fraction.bytes())
            .all(|byte| byte.is_ascii_digit())
    {
        return Err("invalid decimal timestamp".into());
    }
    seconds
        .parse::<u64>()
        .ok()
        .and_then(|seconds| seconds.checked_mul(1_000_000_000))
        .and_then(|seconds| {
            seconds
                .checked_add(fraction.parse::<u64>().ok()? * 10_u64.pow(9 - fraction.len() as u32))
        })
        .ok_or_else(|| "decimal timestamp overflow".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_path_annotated_success_and_refusal() {
        let (name, call) =
            parse("1780000000.014921 fdatasync(5</tmp/a/store.qdb>) = 0 <0.123456>").unwrap();
        assert_eq!(name, Path::new("/tmp/a/store.qdb"));
        assert_eq!(call.end_ns - call.start_ns, 123_456_000);
        assert!(call.success);
        let (_, failure) =
            parse("1780000000.014921 fsync(5</tmp/a/store.qdb>) = -1 EIO <0.001>").unwrap();
        assert!(!failure.success);
        assert!(parse("1780000000.014921 fsync(5</tmp/a/store.qdb> <unfinished ...>").is_err());
        assert!(decimal_nanos("18446744073.709551616").is_err());
    }
}
