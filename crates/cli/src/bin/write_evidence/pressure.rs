use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::{Result, read_text};

const PRESSURE_BYTES_CAP: u64 = 64 * 1024 * 1024;
const SAMPLES_CAP: usize = 130_000;

#[derive(Debug, Deserialize, Serialize)]
pub struct Sample {
    pub unix_ns: u64,
    pub monotonic_ns: u64,
    pub read_ns: u64,
    pub io_some_us: u64,
    pub io_full_us: u64,
    pub cpu_some_us: u64,
    pub device_writes: u64,
    pub device_write_ms: u64,
    pub device_active_ms: u64,
    pub device_in_flight: u64,
}

pub fn watch(
    output: &Path,
    device: &str,
    period_ms: u64,
    wall_secs: u64,
    command: &[OsString],
) -> Result<u8> {
    if !(50..=1_000).contains(&period_ms) || !(1..=6_000).contains(&wall_secs) || command.is_empty()
    {
        return Err("require period 50..=1000 ms, wall 1..=6000 s, and a command".into());
    }
    let device = device_stat_path(device)?;
    let epoch = Instant::now();
    let first = sample(epoch, &device)?;
    let output_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(output)
        .map_err(|err| format!("create fresh {}: {err}", output.display()))?;
    let mut log = BufWriter::new(output_file);
    record(&mut log, &first)?;
    log.flush().map_err(|err| err.to_string())?;
    let mut child = Command::new("timeout")
        .arg("--kill-after=8s")
        .arg(format!("{wall_secs}s"))
        .args(command)
        .spawn()
        .map_err(|err| format!("start bounded command: {err}"))?;
    let (stop, stopped) = mpsc::channel();
    let writer = thread::spawn(move || {
        record_until_done(
            stopped,
            log,
            epoch,
            &device,
            Duration::from_millis(period_ms),
        )
    });
    let exit = child.wait();
    let _ = stop.send(());
    writer
        .join()
        .map_err(|_| "pressure recorder panicked".to_owned())??;
    let code = exit
        .map_err(|err| format!("wait for bounded command: {err}"))?
        .code();
    Ok(code.and_then(|value| u8::try_from(value).ok()).unwrap_or(1))
}

fn record_until_done(
    stopped: mpsc::Receiver<()>,
    mut log: BufWriter<File>,
    epoch: Instant,
    device: &Path,
    period: Duration,
) -> Result<()> {
    for _ in 1..SAMPLES_CAP {
        let finished = stopped.recv_timeout(period) != Err(RecvTimeoutError::Timeout);
        record(&mut log, &sample(epoch, device)?)?;
        if finished {
            return log.flush().map_err(|err| err.to_string());
        }
    }
    Err("pressure sample cap reached before the command terminated".into())
}

fn record(out: &mut BufWriter<File>, sample: &Sample) -> Result<()> {
    serde_json::to_writer(&mut *out, sample).map_err(|err| err.to_string())?;
    out.write_all(b"\n").map_err(|err| err.to_string())
}

fn sample(epoch: Instant, device: &Path) -> Result<Sample> {
    let read_start = Instant::now();
    let io = fs::read_to_string("/proc/pressure/io").map_err(|err| err.to_string())?;
    let cpu = fs::read_to_string("/proc/pressure/cpu").map_err(|err| err.to_string())?;
    let io_some = pressure_total(&io, "some")?;
    let io_full = pressure_total(&io, "full")?;
    let cpu_some = pressure_total(&cpu, "some")?;
    let stat = fs::read_to_string(device).map_err(|err| format!("{}: {err}", device.display()))?;
    let [writes, write_ms, in_flight, active_ms] = device_values(&stat)?;
    let wall = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| err.to_string())?;
    let end = Instant::now();
    Ok(Sample {
        unix_ns: nanos(wall)?,
        monotonic_ns: nanos(end.saturating_duration_since(epoch))?,
        read_ns: nanos(end.saturating_duration_since(read_start))?,
        io_some_us: io_some,
        io_full_us: io_full,
        cpu_some_us: cpu_some,
        device_writes: writes,
        device_write_ms: write_ms,
        device_active_ms: active_ms,
        device_in_flight: in_flight,
    })
}

fn nanos(duration: Duration) -> Result<u64> {
    u64::try_from(duration.as_nanos()).map_err(|_| "nanosecond clock overflow".into())
}

fn device_stat_path(device: &str) -> Result<PathBuf> {
    let (major, minor) = device
        .split_once(':')
        .ok_or_else(|| "expected block-device MAJOR:MINOR".to_owned())?;
    let numeric = |part: &str| {
        !part.is_empty()
            && part.bytes().all(|byte| byte.is_ascii_digit())
            && part.parse::<u32>().is_ok()
    };
    if !numeric(major) || !numeric(minor) {
        return Err("expected numeric block-device MAJOR:MINOR".into());
    }
    Ok(PathBuf::from(format!("/sys/dev/block/{device}/stat")))
}

fn pressure_total(data: &str, kind: &str) -> Result<u64> {
    let mut values = data.lines().filter_map(|line| {
        let mut fields = line.split_ascii_whitespace();
        (fields.next() == Some(kind)).then_some(fields)
    });
    let mut field = values
        .next()
        .ok_or_else(|| format!("missing PSI {kind} line"))?
        .filter_map(|part| part.strip_prefix("total="));
    let value = field
        .next()
        .and_then(|total| total.parse::<u64>().ok())
        .ok_or_else(|| format!("invalid PSI {kind} total"))?;
    if field.next().is_some() || values.next().is_some() {
        return Err(format!("ambiguous PSI {kind} total"));
    }
    Ok(value)
}

fn device_values(data: &str) -> Result<[u64; 4]> {
    let fields: Vec<_> = data.split_ascii_whitespace().take(10).collect();
    let get = |index: usize| {
        fields
            .get(index)
            .and_then(|field| field.parse::<u64>().ok())
            .ok_or_else(|| "short or invalid block device stat".to_owned())
    };
    Ok([get(4)?, get(7)?, get(8)?, get(9)?])
}

pub fn load(path: &Path) -> Result<Vec<Sample>> {
    let mut samples = Vec::<Sample>::new();
    for line in read_text(path, PRESSURE_BYTES_CAP)?.lines() {
        if samples.len() == SAMPLES_CAP {
            return Err("too many pressure samples".into());
        }
        let sample = serde_json::from_str::<Sample>(line).map_err(|err| err.to_string())?;
        if let Some(prior) = samples.last()
            && (sample.unix_ns <= prior.unix_ns
                || sample.monotonic_ns <= prior.monotonic_ns
                || sample.io_some_us < prior.io_some_us
                || sample.io_full_us < prior.io_full_us
                || sample.cpu_some_us < prior.cpu_some_us
                || sample.device_writes < prior.device_writes
                || sample.device_write_ms < prior.device_write_ms
                || sample.device_active_ms < prior.device_active_ms)
        {
            return Err("pressure clocks or cumulative counters moved backward".into());
        }
        samples.push(sample);
    }
    if samples.len() < 2 {
        return Err("pressure data needs at least two samples".into());
    }
    Ok(samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_exact_psi_totals_and_block_fields() {
        let psi = "some avg10=1.00 total=34\nfull avg10=0.12 total=7\n";
        assert_eq!(pressure_total(psi, "some").unwrap(), 34);
        assert_eq!(pressure_total(psi, "full").unwrap(), 7);
        assert!(pressure_total("some total=3 total=4", "some").is_err());
        assert!(pressure_total("full total=0", "some").is_err());
        assert_eq!(
            device_values("1 2 3 4 5 6 7 8 9 10 11").unwrap(),
            [5, 8, 9, 10]
        );
        assert!(device_values("1 2 3 4 5").is_err());
        assert!(device_stat_path("254:0").is_ok());
        assert!(device_stat_path("254:../0").is_err());
    }
}
