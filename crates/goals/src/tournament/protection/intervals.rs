//! D078: reconstruct one sweep of the direct indexed outcome path. No hardware claims.
use super::{BUDGET, CLOSE, HANDOFF, RATE, Result, ensure, sha256_hex};
use crate::{GoalError, canonical::is_sha256};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{BufRead, Read};

mod meter;
mod record;
#[cfg(test)]
mod tests;

const ROWS: &[u8] = include_bytes!("../../../../../docs/research/intervals-078-rows.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../../docs/research/intervals-078-protocol.md");
const CONTROL_PIN: &str = "ee482c7d4e071e5c18d238de55f64e4dd25665b15eaf6ed91a298dcf5790cd08";
const SECOND: u64 = 1_000_000_000;
const MAX_NS: u64 = 10 * SECOND;
const MAX_LINE: u64 = 4096;
pub const MAX_TRACE: u64 = 320 << 20;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Source {
    Synthetic,
    Recorded,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Device {
    id: String,
    hardware: String,
    firmware: String,
    power: String,
    controller: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    schema: String,
    source: Source,
    controls_sha256: String,
    queue_depth: usize,
    link_gbps: u64,
    devices: [Device; 3],
    shared_intervals: Vec<[u32; 3]>,
    capture: String,
    runner: String,
    binary: String,
    clock: String,
    command: String,
    routing: String,
    placement: String,
    fencing: String,
    retention: String,
    shared_load: String,
    budget: String,
    authorization: String,
}

fn pin(s: &str) -> bool {
    is_sha256(s) && s.as_bytes() != [b'0'; 64]
}

impl Inventory {
    fn parse(bytes: &[u8], expected: &str) -> Result<Self> {
        ensure(
            (1..=65536).contains(&bytes.len()) && pin(expected) && sha256_hex(bytes) == expected,
            "invalid inventory size or pin",
        )?;
        ensure(
            bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{'),
            "expected inventory object",
        )?;
        let item: Self = serde_json::from_slice(bytes)?;
        ensure(
            item.schema == "qoredb-goals/interval-inventory/v1"
                && item.controls_sha256 == CONTROL_PIN
                && item.link_gbps == 100
                && (1..=4096).contains(&item.queue_depth)
                && item.shared_intervals.len() == 60
                && item.shared_intervals.iter().flatten().all(|&n| n <= 16_384)
                && item.shared_intervals.iter().flatten().copied().sum::<u32>() <= 250_000,
            "unexpected D078 controls, queue depth or background inventory",
        )?;
        for value in [
            &item.capture,
            &item.runner,
            &item.binary,
            &item.clock,
            &item.command,
            &item.routing,
            &item.placement,
            &item.fencing,
            &item.retention,
            &item.shared_load,
            &item.budget,
            &item.authorization,
        ] {
            ensure(pin(value), "invalid setup reference")?;
        }
        for (i, d) in item.devices.iter().enumerate() {
            ensure(
                [&d.id, &d.hardware, &d.firmware, &d.power, &d.controller]
                    .iter()
                    .all(|s| pin(s)),
                "invalid device reference",
            )?;
            ensure(
                item.devices[..i]
                    .iter()
                    .all(|v| v.id != d.id && v.power != d.power && v.controller != d.controller),
                "aliased device, power or controller domain",
            )?;
        }
        Ok(item)
    }
}

// Only the embedded D076 inventory sets cost and offered work, never the trace.
#[derive(Deserialize)]
struct Window {
    label: String,
    pending: bool,
    late: bool,
    count: u64,
    budget_ns: u64,
    non_device_ns: u64,
    cpu_ns: u64,
}

impl Window {
    fn occupancy(&self) -> bool {
        self.label == "occupancy"
    }
    fn vote_bytes(&self) -> u64 {
        if self.label.starts_with("steady:")
            || matches!(self.label.as_str(), "Guarded:1" | "Guarded:2")
        {
            24_576
        } else {
            28_672
        }
    }
    fn due(&self, seq: u64) -> bool {
        (seq + 1).is_multiple_of(3) || seq + 1 == self.count
    }
}

fn windows() -> Result<Vec<Window>> {
    ensure(
        sha256_hex(ROWS) == CONTROL_PIN,
        "D076 indexed outcome rows changed",
    )?;
    let mut rows: Vec<Window> = serde_json::from_slice(ROWS)?;
    ensure(rows.len() == 56, "invalid frozen control count")?;
    for pending in [false, true] {
        for late in [false, true] {
            rows.push(Window {
                label: "occupancy".into(),
                pending,
                late,
                count: RATE,
                budget_ns: BUDGET,
                non_device_ns: 0,
                cpu_ns: 0,
            });
        }
    }
    Ok(rows)
}

struct Lines<R> {
    reader: R,
    raw: Vec<u8>,
    hash: Sha256,
    bytes: u64,
    number: u64,
}

impl<R: BufRead> Lines<R> {
    fn read<T: DeserializeOwned>(&mut self) -> Result<T> {
        self.raw.clear();
        self.number += 1;
        let n = (&mut self.reader)
            .take(MAX_LINE + 1)
            .read_until(b'\n', &mut self.raw)? as u64;
        self.bytes += n;
        if n > MAX_LINE
            || self.bytes > MAX_TRACE
            || self.raw.first() != Some(&b'{')
            || self.raw.last() != Some(&b'\n')
        {
            return Err(GoalError::Invalid(format!(
                "missing, truncated or oversized trace record {}",
                self.number
            )));
        }
        self.hash.update(&self.raw);
        serde_json::from_slice(&self.raw)
            .map_err(|_| GoalError::Invalid(format!("invalid trace record {}", self.number)))
    }

    fn finish(mut self, expected: &str) -> Result<()> {
        ensure(
            self.reader.fill_buf()?.is_empty(),
            "unaccounted trailing trace data",
        )?;
        ensure(
            crate::canonical::finish_sha256(self.hash) == expected,
            "trace pin differs",
        )
    }
}

/// Consume exactly the independently scheduled offers and background intervals.
/// A fit means the submitted clocks fit the arithmetic, not that a setup exists.
pub fn verify(
    inventory: &[u8],
    inventory_pin: &str,
    trace: impl BufRead,
    trace_pin: &str,
) -> Result<Value> {
    let inv = Inventory::parse(inventory, inventory_pin)?;
    ensure(pin(trace_pin), "invalid trace pin")?;
    let mut lines = Lines {
        reader: trace,
        raw: Vec::new(),
        hash: Sha256::new(),
        bytes: 0,
        number: 0,
    };
    let mut outcomes = [0u64; 3];
    let mut misses = 0;
    let mut reports = Vec::new();
    for (row, window) in windows()?.iter().enumerate() {
        let expected = record::Context {
            row,
            window,
            source: inv.source,
            inventory: inventory_pin,
        };
        let mut counts = meter::Meter::default();
        for seq in 0..window.count {
            let offer: record::Offer = lines.read()?;
            offer
                .apply(&expected, seq, &mut counts)
                .map_err(|e| GoalError::Invalid(format!("row {row} offer {seq}: {e}")))?;
        }
        for (device, &n) in inv.shared_intervals[row].iter().enumerate() {
            for seq in 0..n {
                let extra: record::Background = lines.read()?;
                extra.apply(&expected, device, seq, &mut counts)?;
            }
        }
        for (sum, count) in outcomes.iter_mut().zip(counts.status) {
            *sum += count;
        }
        let report = counts.finish(row, window, inv.queue_depth)?;
        misses += usize::from(report["fits"] == false);
        reports.push(report);
    }
    lines.finish(trace_pin)?;
    let [ack, refused, incomplete] = outcomes;
    let status = if incomplete != 0 {
        "incomplete"
    } else if misses != 0 {
        "timing_refuted"
    } else {
        "timing_fit_only"
    };
    Ok(json!({
        "schema":"qoredb-goals/interval-review/v1","status":status,"source":inv.source,
        "path":"indexed_outcome","link_gbps":100,"controls_sha256":CONTROL_PIN,
        "protocol_sha256":sha256_hex(PROTOCOL),"inventory_sha256":inventory_pin,"trace_sha256":trace_pin,
        "offered":ack+refused+incomplete,"acknowledged":ack,"refused":refused,"incomplete":incomplete,
        "nonfitting_windows":misses,"windows":reports,
        "unverified_mandatory_checks":crate::qoredb_gate().checks.iter().filter(|c|c.mandatory).count(),
        "hardware_verified":false,"power_loss_verified":false,"representative":false,
        "implementation_admitted":false,"promotion":false,"deployment_authorized":false,"qualification_evidence":false
    }))
}
