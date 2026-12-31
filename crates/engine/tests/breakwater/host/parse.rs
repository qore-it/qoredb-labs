use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

const READ_CAP: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub at_us: i64,
    pub cpu_total: u64,
    pub cpu_busy: u64,
    pub cpu_some_us: u64,
    pub io_some_us: u64,
    pub io_full_us: u64,
    pub memory_some_us: u64,
    pub avail_kib: u64,
    pub dirty_kib: u64,
    pub writeback_kib: u64,
    pub dev_writes: u64,
    pub dev_write_ms: u64,
    pub dev_busy_ms: u64,
    pub dev_weighted_ms: u64,
    pub dev_inflight: u64,
    pub run_ns: u64,
    pub wait_ns: u64,
}

#[derive(Clone)]
pub(super) struct Paths {
    schedstat: PathBuf,
    device: PathBuf,
}

pub(super) fn paths(dir: &Path) -> io::Result<Paths> {
    let metadata = fs::metadata(dir)?;
    if !metadata.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "scratch path is not a directory",
        ));
    }
    let device = PathBuf::from(format!(
        "/sys/dev/block/{}:{}/stat",
        rustix::fs::major(metadata.dev()),
        rustix::fs::minor(metadata.dev())
    ));
    let thread = fs::canonicalize("/proc/thread-self")?;
    Ok(Paths {
        schedstat: thread.join("schedstat"),
        device,
    })
}

pub(super) fn read(paths: &Paths) -> io::Result<Sample> {
    let stat = read_bounded(Path::new("/proc/stat"))?;
    let (cpu_busy, cpu_total) = parse_cpu(&stat)?;
    let cpu_pressure = read_bounded(Path::new("/proc/pressure/cpu"))?;
    let io_pressure = read_bounded(Path::new("/proc/pressure/io"))?;
    let memory_pressure = read_bounded(Path::new("/proc/pressure/memory"))?;
    let memory = read_bounded(Path::new("/proc/meminfo"))?;
    let sched = read_bounded(&paths.schedstat)?;
    let device = read_bounded(&paths.device)?;
    let (run_ns, wait_ns) = parse_sched(&sched)?;
    let device_values = parse_device(&device)?;
    Ok(Sample {
        at_us: 0,
        cpu_total,
        cpu_busy,
        cpu_some_us: pressure_total(&cpu_pressure, "some")?,
        io_some_us: pressure_total(&io_pressure, "some")?,
        io_full_us: pressure_total(&io_pressure, "full")?,
        memory_some_us: pressure_total(&memory_pressure, "some")?,
        avail_kib: meminfo(&memory, "MemAvailable:")?,
        dirty_kib: meminfo(&memory, "Dirty:")?,
        writeback_kib: meminfo(&memory, "Writeback:")?,
        dev_writes: device_values[4],
        dev_write_ms: device_values[7],
        dev_busy_ms: device_values[9],
        dev_weighted_ms: device_values[10],
        dev_inflight: device_values[8],
        run_ns,
        wait_ns,
    })
}

fn bad(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn read_bounded(path: &Path) -> io::Result<String> {
    let mut input = File::open(path)?.take(READ_CAP + 1);
    let mut text = String::new();
    input.read_to_string(&mut text)?;
    if text.len() as u64 > READ_CAP {
        return Err(bad("telemetry input cap exceeded"));
    }
    Ok(text)
}

fn parse_cpu(data: &str) -> io::Result<(u64, u64)> {
    let line = data
        .lines()
        .find(|line| line.starts_with("cpu "))
        .ok_or_else(|| bad("missing aggregate CPU line"))?;
    let values = line
        .split_ascii_whitespace()
        .skip(1)
        .map(|field| field.parse::<u64>().map_err(|_| bad("invalid CPU time")))
        .collect::<io::Result<Vec<_>>>()?;
    if values.len() < 8 {
        return Err(bad("short aggregate CPU line"));
    }
    let mut total = 0u64;
    for value in &values[..8] {
        total = total
            .checked_add(*value)
            .ok_or_else(|| bad("CPU time overflow"))?;
    }
    let idle = values[3]
        .checked_add(values[4])
        .ok_or_else(|| bad("CPU idle overflow"))?;
    let busy = total
        .checked_sub(idle)
        .ok_or_else(|| bad("CPU busy underflow"))?;
    Ok((busy, total))
}

fn pressure_total(data: &str, kind: &str) -> io::Result<u64> {
    let mut lines = data.lines().filter_map(|line| {
        let mut fields = line.split_ascii_whitespace();
        (fields.next() == Some(kind)).then_some(fields)
    });
    let mut fields = lines
        .next()
        .ok_or_else(|| bad("missing pressure line"))?
        .filter_map(|part| part.strip_prefix("total="));
    let value = fields
        .next()
        .and_then(|total| total.parse::<u64>().ok())
        .ok_or_else(|| bad("invalid pressure total"))?;
    if fields.next().is_some() || lines.next().is_some() {
        return Err(bad("ambiguous pressure total"));
    }
    Ok(value)
}

fn meminfo(data: &str, key: &'static str) -> io::Result<u64> {
    for line in data.lines() {
        if let Some(rest) = line.strip_prefix(key) {
            return rest
                .split_ascii_whitespace()
                .next()
                .and_then(|value| value.parse::<u64>().ok())
                .ok_or_else(|| bad("invalid memory field"));
        }
    }
    Err(bad("missing memory field"))
}

fn parse_sched(data: &str) -> io::Result<(u64, u64)> {
    let mut fields = data.split_ascii_whitespace();
    let run = fields
        .next()
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or_else(|| bad("invalid writer run time"))?;
    let wait = fields
        .next()
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or_else(|| bad("invalid writer wait time"))?;
    Ok((run, wait))
}

fn parse_device(data: &str) -> io::Result<[u64; 11]> {
    let mut values = [0u64; 11];
    let mut count = 0;
    for field in data.split_ascii_whitespace().take(11) {
        values[count] = field
            .parse::<u64>()
            .map_err(|_| bad("invalid device stat"))?;
        count += 1;
    }
    if count != 11 {
        return Err(bad("short block device stat"));
    }
    Ok(values)
}
