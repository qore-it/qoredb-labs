use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::correlate::{self, Joined, STALL_NS, Window, WriteSpan};
use super::{Result, pressure, read_text, trace};

const REPORT_BYTES_CAP: u64 = 8 * 1024 * 1024;
const OPS_BYTES_CAP: u64 = 32 * 1024 * 1024;
const OPS_CAP: u64 = 200_000;
const CLASSES: [&str; 4] = ["write", "point_latest", "range_page", "feed_page"];

#[derive(Deserialize)]
struct Study {
    schema: String,
    claim: String,
    promotion_eligible: bool,
    ok: bool,
    config: Config,
    cells: Vec<Cell>,
}

#[derive(Deserialize)]
struct Config {
    initial_transactions: u64,
    offered_cycles: u64,
    ops_per_cycle: u64,
    paced_interval_us: u64,
    repeats: u32,
    input_digest: String,
}

#[derive(Deserialize)]
struct Cell {
    cell: String,
    repeat: u32,
    recovery_mode: String,
    lane: String,
    input_digest: String,
    oracle_ok: bool,
    bounded: bool,
    error_count: u64,
    offered_ops: u64,
    completed_ops: u64,
    committed: u64,
    final_head: u64,
    p99_ns: Option<u64>,
    audit: Audit,
    evidence: Option<Evidence>,
    window: Option<WindowSource>,
}

#[derive(Deserialize)]
struct Audit {
    audited_through: u64,
    pages: u64,
    service_ns: u64,
    target_head: u64,
}

#[derive(Deserialize)]
struct Evidence {
    enabled: bool,
    path: Option<PathBuf>,
    lines: Option<u64>,
    capped: Option<bool>,
    dropped: Option<u64>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct WindowSource {
    start_unix_ns: Option<u64>,
    end_unix_ns: Option<u64>,
    wall_ns: u64,
}

#[derive(Deserialize)]
struct Op {
    cell: String,
    repeat: u32,
    op: String,
    cycle: u64,
    offered_ns: u64,
    product_start_ns: u64,
    product_end_ns: u64,
    completion_ns: u64,
    product_ns: u64,
    queue_ns: u64,
    outcome: String,
    write: Option<WritePhases>,
}

#[derive(Deserialize)]
struct WritePhases {
    sequence: Option<u64>,
    timing_present: bool,
    writer_acquire_ns: Option<u64>,
    durable_commit_ns: Option<u64>,
    ack_ns: Option<u64>,
}

#[derive(Serialize)]
pub struct Report {
    schema: &'static str,
    claim: &'static str,
    promotion_eligible: bool,
    study_ok: bool,
    pub all_mapped: bool,
    stall_threshold_ns: u64,
    pressure_samples: usize,
    pressure_max_gap_ns: u64,
    pressure_read_max_ns: u64,
    unexpected_authorities: Vec<PathBuf>,
    cells: Vec<CellReport>,
}

#[derive(Serialize)]
struct CellReport {
    cell: String,
    repeat: u32,
    recovery_mode: String,
    lane: String,
    p99_ns: Option<u64>,
    audit_pages: u64,
    end_debt: u64,
    timing: Option<WriteTotals>,
    sync: Option<Joined>,
    pressure_complete: bool,
    error: Option<String>,
}

#[derive(Serialize)]
struct WriteTotals {
    writes: usize,
    stall_count: usize,
    longest_durable_ns: u64,
    median_durable_ns: u64,
    p99_durable_ns: u64,
    durable_total_ns: u64,
}

pub fn inspect(
    report: &Path,
    pressure_file: &Path,
    trace_files: &[PathBuf],
    by_span: bool,
) -> Result<Report> {
    let study: Study = serde_json::from_str(&read_text(report, REPORT_BYTES_CAP)?)
        .map_err(|err| err.to_string())?;
    validate_study(&study)?;
    let samples = pressure::load(pressure_file)?;
    let mut calls = trace::load(trace_files)?;
    let cells: Vec<_> = study
        .cells
        .iter()
        .map(|cell| inspect_cell(cell, &study.config, &samples, &mut calls, by_span))
        .collect();
    let all_mapped = study.ok
        && calls.is_empty()
        && cells
            .iter()
            .all(|cell| cell.error.is_none() && cell.pressure_complete);
    Ok(Report {
        schema: if by_span {
            "qoredb-write-evidence/by-span/v1"
        } else {
            "qoredb-write-evidence/v1"
        },
        claim: "none",
        promotion_eligible: false,
        study_ok: study.ok,
        all_mapped,
        stall_threshold_ns: STALL_NS,
        pressure_samples: samples.len(),
        pressure_max_gap_ns: samples
            .windows(2)
            .map(|pair| pair[1].monotonic_ns - pair[0].monotonic_ns)
            .max()
            .unwrap_or(0),
        pressure_read_max_ns: samples
            .iter()
            .map(|sample| sample.read_ns)
            .max()
            .unwrap_or(0),
        unexpected_authorities: calls.into_keys().collect(),
        cells,
    })
}

fn validate_study(study: &Study) -> Result<()> {
    if study.schema != "qoredb-write-study/v1" || study.claim != "none" || study.promotion_eligible
    {
        return Err("expected a non-promotion write diagnostic report".into());
    }
    let config = &study.config;
    if config.ops_per_cycle != 4
        || config.offered_cycles == 0
        || config.offered_cycles.saturating_mul(4) > OPS_CAP
        || config
            .initial_transactions
            .checked_add(config.offered_cycles)
            .is_none()
        || !(1..=100_000).contains(&config.paced_interval_us)
        || !(1..=20).contains(&config.repeats)
        || study.cells.len() != config.repeats as usize * 6
    {
        return Err("invalid write diagnostic workload geometry".into());
    }
    let mut distinct = BTreeSet::new();
    for cell in &study.cells {
        if cell.repeat >= config.repeats
            || !matches!(cell.recovery_mode.as_str(), "scan" | "allocator_snapshot")
            || !matches!(cell.lane.as_str(), "inline" | "separate" | "off")
            || cell.cell != format!("{}_{}", cell.recovery_mode, cell.lane)
            || !distinct.insert((cell.repeat, cell.cell.as_str()))
        {
            return Err("missing, duplicate or malformed write diagnostic cell".into());
        }
    }
    Ok(())
}

fn inspect_cell(
    cell: &Cell,
    config: &Config,
    samples: &[pressure::Sample],
    all_calls: &mut BTreeMap<PathBuf, Vec<trace::SyncCall>>,
    by_span: bool,
) -> CellReport {
    let mut result = CellReport {
        cell: cell.cell.clone(),
        repeat: cell.repeat,
        recovery_mode: cell.recovery_mode.clone(),
        lane: cell.lane.clone(),
        p99_ns: cell.p99_ns,
        audit_pages: cell.audit.pages,
        end_debt: cell
            .audit
            .target_head
            .saturating_sub(cell.audit.audited_through),
        timing: None,
        sync: None,
        pressure_complete: false,
        error: None,
    };
    let observed = (|| {
        let path = validate_cell(cell, config)?;
        let source = cell
            .window
            .as_ref()
            .ok_or_else(|| "missing foreground window".to_owned())?;
        let window = Window {
            start_unix_ns: source
                .start_unix_ns
                .ok_or_else(|| "missing wall-clock start".to_owned())?,
            end_unix_ns: source
                .end_unix_ns
                .ok_or_else(|| "missing wall-clock end".to_owned())?,
            duration_ns: source.wall_ns,
        };
        let writes = load_writes(path, cell, config, window.duration_ns)?;
        result.timing = Some(totals(&writes)?);
        let authority = path
            .parent()
            .ok_or_else(|| "trace path has no parent".to_owned())?
            .join(format!("repeat-{}-{}", cell.repeat, cell.cell))
            .join("store.qdb");
        let calls = all_calls
            .remove(&authority)
            .ok_or_else(|| format!("no trace for authority {}", authority.display()))?;
        correlate::join(window, &writes, &calls, samples, by_span)
    })();
    match observed {
        Ok(joined) => {
            let window_covered = cell.window.as_ref().is_some_and(|window| {
                window
                    .end_unix_ns
                    .zip(window.start_unix_ns)
                    .is_some_and(|(end, start)| {
                        joined.window_pressure.covered_ns == end.saturating_sub(start)
                    })
            });
            result.pressure_complete = window_covered
                && joined.stalls.iter().all(|stall| {
                    stall.pressure.covered_ns
                        == stall.last_sync_end_unix_ns - stall.first_sync_unix_ns
                });
            result.sync = Some(joined);
        }
        Err(reason) => result.error = Some(reason),
    }
    result
}

fn validate_cell<'a>(cell: &'a Cell, config: &Config) -> Result<&'a Path> {
    if !cell.oracle_ok
        || !cell.bounded
        || cell.error_count != 0
        || cell.input_digest != config.input_digest
        || cell.offered_ops != config.offered_cycles * 4
        || cell.completed_ops != cell.offered_ops
        || cell.committed != config.offered_cycles
        || cell.final_head != config.initial_transactions + cell.committed
        || cell.audit.target_head != cell.final_head
        || cell.audit.audited_through > cell.final_head
    {
        return Err("cell has incomplete work or mismatched workload, targets or oracle".into());
    }
    if cell.lane == "off"
        && (cell.audit.audited_through != 0 || cell.audit.pages != 0 || cell.audit.service_ns != 0)
    {
        return Err("audit-off cell credited measured verification work".into());
    }
    let evidence = cell
        .evidence
        .as_ref()
        .ok_or_else(|| "missing operation evidence".to_owned())?;
    if !evidence.enabled
        || evidence.lines != Some(cell.completed_ops)
        || evidence.capped != Some(false)
        || evidence.dropped != Some(0)
        || evidence.error.is_some()
    {
        return Err("operation evidence missing, capped or incomplete".into());
    }
    evidence
        .path
        .as_deref()
        .ok_or_else(|| "missing operation trace path".into())
}

fn load_writes(
    path: &Path,
    cell: &Cell,
    config: &Config,
    window_end: u64,
) -> Result<Vec<WriteSpan>> {
    let contents = read_text(path, OPS_BYTES_CAP)?;
    let mut completions = Vec::with_capacity(cell.completed_ops as usize);
    let mut writes = Vec::with_capacity(cell.committed as usize);
    let mut last_return = 0;
    for (index, line) in contents.lines().enumerate() {
        let op: Op =
            serde_json::from_str(line).map_err(|err| format!("trace row {}: {err}", index + 1))?;
        let slot = index % 4;
        let cycle = (index / 4) as u64;
        if index as u64 >= cell.offered_ops
            || op.cycle != cycle
            || op.op != CLASSES[slot]
            || op.cell != cell.cell
            || op.repeat != cell.repeat
            || op.outcome != "ok"
            || op.offered_ns != index as u64 * config.paced_interval_us * 1_000
            || op.product_start_ns < op.offered_ns
            || op.product_start_ns < last_return
            || op.product_end_ns < op.product_start_ns
            || op.product_end_ns > window_end
            || op.queue_ns != op.product_start_ns - op.offered_ns
            || op.product_ns != op.product_end_ns - op.product_start_ns
            || op.completion_ns != op.product_end_ns - op.offered_ns
        {
            return Err(format!(
                "work identity or timing inconsistent at operation {}",
                index + 1
            ));
        }
        completions.push(op.completion_ns);
        last_return = op.product_end_ns;
        if slot == 0 {
            let sequence = config.initial_transactions + cycle + 1;
            let phase = op
                .write
                .ok_or_else(|| format!("missing write phase for ACK {sequence}"))?;
            let (Some(acquire), Some(durable)) = (phase.writer_acquire_ns, phase.durable_commit_ns)
            else {
                return Err(format!("missing timed phase for ACK {sequence}"));
            };
            if !phase.timing_present
                || phase.sequence != Some(sequence)
                || phase.ack_ns != Some(op.product_end_ns)
                || durable.saturating_add(acquire) > op.product_ns
            {
                return Err(format!("invalid write timing or ACK {sequence}"));
            }
            writes.push(WriteSpan {
                cycle,
                sequence,
                start_ns: op.product_start_ns,
                end_ns: op.product_end_ns,
                durable_ns: durable,
            });
        } else if op.write.is_some() {
            return Err("unexpected write timing on a read".into());
        }
    }
    if completions.len() as u64 != cell.completed_ops || writes.len() as u64 != cell.committed {
        return Err("raw operation counts do not reconcile".into());
    }
    completions.sort_unstable();
    if percentile(&completions, 99) != cell.p99_ns {
        return Err("raw operation p99 differs from the study report".into());
    }
    Ok(writes)
}

fn totals(writes: &[WriteSpan]) -> Result<WriteTotals> {
    let mut times: Vec<_> = writes.iter().map(|write| write.durable_ns).collect();
    let sum = times
        .iter()
        .try_fold(0u64, |sum, value| sum.checked_add(*value))
        .ok_or_else(|| "durable write time overflow".to_owned())?;
    times.sort_unstable();
    Ok(WriteTotals {
        writes: times.len(),
        stall_count: times.iter().filter(|&&time| time >= STALL_NS).count(),
        longest_durable_ns: times
            .last()
            .copied()
            .ok_or_else(|| "missing writes".to_owned())?,
        median_durable_ns: percentile(&times, 50).expect("nonempty"),
        p99_durable_ns: percentile(&times, 99).expect("nonempty"),
        durable_total_ns: sum,
    })
}

fn percentile(sorted: &[u64], percentile: usize) -> Option<u64> {
    if sorted.is_empty() {
        None
    } else {
        sorted
            .get(((sorted.len() - 1) * percentile + 50) / 100)
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_nearest_rank_to_index_like_the_workload_runner() {
        assert_eq!(percentile(&[1, 2, 3, 4], 50), Some(3));
        assert_eq!(percentile(&[1, 2, 3, 4], 99), Some(4));
        assert_eq!(percentile(&[], 99), None);
    }
}
