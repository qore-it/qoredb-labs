use serde::Deserialize;
use serde_json::{Value, json};

pub const H: u64 = 30_720;
pub const C: u64 = 2_048;
pub const MAX_V: u64 = 28_672;
pub const RATE: u64 = 12_563;
pub const BUDGET_NS: u64 = 800_000_000;
pub const TAG: u64 = 512;
pub const WIRE_BYTES: u64 = 31_232;
pub const WIRE_GBPS: u64 = 100;
pub const H_TRANSFER_ELAPSED: u64 = 5_919;
pub const H_TRANSFER_CPU: u64 = 3_920;
pub const H_VERIFY_PASS_BYTES: u64 = 61_440;
pub const HOT_BASE_BYTES: u64 = 2 * H + 1_024;
pub const HOT_LIMIT_BYTES: u64 = 65_536;
pub const RECEIVE_WORKSPACE_REUSED_BYTES: u64 = H;
pub const RETAINED_STARTUP_NS: u64 = 16_000;
pub const ROWS_PIN: &str = "ee482c7d4e071e5c18d238de55f64e4dd25665b15eaf6ed91a298dcf5790cd08";
pub const PROTOCOL_PIN: &str = "66bdd76e42635ab8cacc7d7020bf3ff0c70071af894c8dcfe1415c03ec38ee2c";
pub const RATES: [Option<u64>; 8] = [
    Some(1),
    Some(2),
    Some(4),
    Some(5),
    Some(8),
    Some(16),
    Some(32),
    None,
];
pub const PACKETS: [&[u64]; 5] = [&[4_096], &[4_096, 4_096], &[4_096, 20_480], &[30_720], &[]];

#[derive(Clone, Debug)]
pub struct Row {
    pub label: String,
    pub pending: bool,
    pub late: bool,
    pub n: u64,
    pub c: u64,
    pub budget_ns: u64,
    pub common: u128,
    pub cpu_prior: u128,
    pub vote_bytes: u64,
}

#[derive(Deserialize)]
struct RawRow {
    label: String,
    pending: bool,
    late: bool,
    link: u64,
    count: u64,
    budget_ns: u64,
    non_device_ns: u64,
    cpu_ns: u64,
}

#[derive(Clone, Debug)]
pub struct RowFailure {
    pub label: String,
    pub pending: bool,
    pub late: bool,
    pub elapsed: u128,
    pub cpu: u128,
    pub elapsed_deficit: u128,
    pub cpu_deficit: u128,
}

#[derive(Clone, Debug)]
pub struct Eval {
    pub fits: bool,
    pub occupancy: u128,
    pub occupancy_deficit: u128,
    pub failures: Vec<RowFailure>,
}

#[derive(Clone, Debug)]
pub struct Inversion {
    pub status: &'static str,
    pub fits_at_zero: bool,
    pub x_max: Option<u64>,
    pub x_unbounded: bool,
    pub x_16000_fits: bool,
    pub checked_x: Option<u64>,
    pub binding: Option<Value>,
}

pub fn as_u64(value: u128) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

pub fn byte_time(bytes: u64, rate: Option<u64>) -> u128 {
    rate.map_or(0, |r| u128::from(bytes).div_ceil(u128::from(r)))
}

pub fn vote_size(label: &str) -> u64 {
    if label.starts_with("steady:") || matches!(label, "Guarded:1" | "Guarded:2") {
        24_576
    } else {
        28_672
    }
}

pub fn parse_rows(bytes: &[u8], expected_pin: &str) -> Result<Vec<Row>, String> {
    if expected_pin != ROWS_PIN || qoredb_goals::canonical::sha256_hex(bytes) != ROWS_PIN {
        return Err("pinned D076 indexed outcome rows changed".into());
    }
    let raw: Vec<RawRow> =
        serde_json::from_slice(bytes).map_err(|err| format!("invalid rows: {err}"))?;
    if raw.len() != 56 {
        return Err(format!("expected 56 rows, got {}", raw.len()));
    }
    let mut rows = Vec::with_capacity(raw.len());
    for row in raw {
        let n = row.count;
        if row.label.is_empty()
            || row.link != 100
            || n == 0
            || n > RATE
            || row.budget_ns == 0
            || row.budget_ns > BUDGET_NS
        {
            return Err(format!("invalid row envelope: {}", row.label));
        }
        let c = n.div_ceil(3);
        let p = (n + c)
            .checked_mul(1_000)
            .ok_or_else(|| "placeholder overflow".to_string())?;
        if row.non_device_ns < p || row.cpu_ns < 2 * p {
            return Err(format!("row below placeholder: {}", row.label));
        }
        let common = u128::from(row.non_device_ns - p);
        let cpu_prior = u128::from(row.cpu_ns - 2 * p);
        let removed_elapsed = u128::from(n) * u128::from(H_TRANSFER_ELAPSED);
        let removed_cpu = u128::from(n) * u128::from(H_TRANSFER_CPU);
        if common < removed_elapsed || cpu_prior < removed_cpu {
            return Err(format!("row below resident basis: {}", row.label));
        }
        rows.push(Row {
            vote_bytes: vote_size(&row.label),
            label: row.label,
            pending: row.pending,
            late: row.late,
            n,
            c,
            budget_ns: row.budget_ns,
            common,
            cpu_prior,
        });
    }
    Ok(rows)
}

pub fn direct_row_times(row: &Row, rate: Option<u64>, t: u64) -> (u128, u128) {
    let startup = u128::from(t);
    let htime = startup + byte_time(H, rate);
    let vtime = startup + byte_time(row.vote_bytes, rate);
    let ctime = startup + byte_time(C, rate);
    let elapsed = row.common + u128::from(row.n) * (htime + vtime) + u128::from(row.c) * ctime;
    let cpu = row.cpu_prior + 2 * (u128::from(row.n) * htime + u128::from(row.c) * ctime);
    (elapsed, cpu)
}

pub fn direct_eval(rows: &[Row], rate: Option<u64>, t: u64) -> Eval {
    let startup = u128::from(t);
    let htime = startup + byte_time(H, rate);
    let max_vtime = startup + byte_time(MAX_V, rate);
    let ctime = startup + byte_time(C, rate);
    let occupancy = u128::from(RATE) * (htime + max_vtime) + u128::from(RATE.div_ceil(3)) * ctime;
    let mut failures = Vec::new();
    for row in rows {
        let (elapsed, cpu) = direct_row_times(row, rate, t);
        let elapsed_deficit = elapsed.saturating_sub(u128::from(row.budget_ns));
        let cpu_deficit = cpu.saturating_sub(4 * u128::from(row.budget_ns));
        if elapsed_deficit > 0 || cpu_deficit > 0 {
            failures.push(RowFailure {
                label: row.label.clone(),
                pending: row.pending,
                late: row.late,
                elapsed,
                cpu,
                elapsed_deficit,
                cpu_deficit,
            });
        }
    }
    let occupancy_deficit = occupancy.saturating_sub(u128::from(BUDGET_NS));
    Eval {
        fits: failures.is_empty() && occupancy_deficit == 0,
        occupancy,
        occupancy_deficit,
        failures,
    }
}

pub fn max_direct_start(rows: &[Row], rate: Option<u64>, occupancy_only: bool) -> Option<u64> {
    let fits = |t: u64| {
        let eval = direct_eval(rows, rate, t);
        if occupancy_only {
            eval.occupancy_deficit == 0
        } else {
            eval.failures.is_empty()
        }
    };
    if !fits(0) {
        return None;
    }
    let mut lo = 0u64;
    let mut hi = 1_000_000u64;
    while fits(hi) {
        if hi == u64::MAX {
            return None;
        }
        hi = hi.saturating_mul(2);
    }
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(lo)
}

pub fn direct_limits(rows: &[Row], rate: Option<u64>) -> (Option<u64>, Option<u64>, Option<u64>) {
    let foreground = max_direct_start(rows, rate, false);
    let device = max_direct_start(rows, rate, true);
    let limit = match (foreground, device) {
        (Some(f), Some(d)) => Some(f.min(d)),
        _ => None,
    };
    (limit, foreground, device)
}

pub fn read_wire_bytes(b: u64) -> u128 {
    u128::from(b) + u128::from(TAG)
}

pub fn read_fixed_elapsed(b: u64) -> u128 {
    let wire = read_wire_bytes(b);
    1_500 + (8 * wire).div_ceil(u128::from(WIRE_GBPS)) + (2 * wire).div_ceil(32)
}

pub fn read_fixed_cpu(b: u64) -> u128 {
    let wire = read_wire_bytes(b);
    2_000 + (2 * wire).div_ceil(32)
}

pub fn read_elapsed(b: u64, rate: Option<u64>, x: u64) -> u128 {
    read_fixed_elapsed(b)
        .saturating_add(byte_time(b, rate))
        .saturating_add(u128::from(x))
}

pub fn read_cpu(b: u64, rate: Option<u64>, x: u64) -> u128 {
    let service = byte_time(b, rate).saturating_add(u128::from(x));
    read_fixed_cpu(b).saturating_add(2 * service)
}

pub fn read_busy(b: u64, rate: Option<u64>, x: u64) -> u128 {
    byte_time(b, rate).saturating_add(u128::from(x))
}

fn packet_sum(packets: &[u64], f: impl Fn(u64) -> u128) -> u128 {
    packets
        .iter()
        .fold(0u128, |acc, &b| acc.saturating_add(f(b)))
}

pub fn resident_eval(rows: &[Row], rate: Option<u64>, packets: &[u64], x: u64) -> Eval {
    let reads_elapsed = packet_sum(packets, |b| read_elapsed(b, rate, x));
    let reads_cpu = packet_sum(packets, |b| read_cpu(b, rate, x));
    let read_busy = packet_sum(packets, |b| read_busy(b, rate, x));
    let max_vtime = u128::from(RETAINED_STARTUP_NS) + byte_time(MAX_V, rate);
    let ctime = u128::from(RETAINED_STARTUP_NS) + byte_time(C, rate);
    let occupancy =
        u128::from(RATE) * (max_vtime + read_busy) + u128::from(RATE.div_ceil(3)) * ctime;
    let mut failures = Vec::new();
    for row in rows {
        let n = u128::from(row.n);
        let c = u128::from(row.c);
        let basis_elapsed = row
            .common
            .saturating_sub(n * u128::from(H_TRANSFER_ELAPSED));
        let basis_cpu = row.cpu_prior.saturating_sub(n * u128::from(H_TRANSFER_CPU));
        let vtime = u128::from(RETAINED_STARTUP_NS) + byte_time(row.vote_bytes, rate);
        let elapsed = basis_elapsed
            .saturating_add(n.saturating_mul(reads_elapsed))
            .saturating_add(n.saturating_mul(vtime))
            .saturating_add(c.saturating_mul(ctime));
        let cpu = basis_cpu
            .saturating_add(n.saturating_mul(reads_cpu))
            .saturating_add(2 * c.saturating_mul(ctime));
        let elapsed_deficit = elapsed.saturating_sub(u128::from(row.budget_ns));
        let cpu_deficit = cpu.saturating_sub(4 * u128::from(row.budget_ns));
        if elapsed_deficit > 0 || cpu_deficit > 0 {
            failures.push(RowFailure {
                label: row.label.clone(),
                pending: row.pending,
                late: row.late,
                elapsed,
                cpu,
                elapsed_deficit,
                cpu_deficit,
            });
        }
    }
    let occupancy_deficit = occupancy.saturating_sub(u128::from(BUDGET_NS));
    Eval {
        fits: failures.is_empty() && occupancy_deficit == 0,
        occupancy,
        occupancy_deficit,
        failures,
    }
}

pub fn binding(eval: &Eval) -> Value {
    // Report the largest absolute deficit, preserving inventory order on ties.
    if let Some(failure) = eval
        .failures
        .iter()
        .rev()
        .max_by_key(|r| r.elapsed_deficit.max(r.cpu_deficit))
        .filter(|r| r.elapsed_deficit.max(r.cpu_deficit) >= eval.occupancy_deficit)
    {
        let deficit = failure.elapsed_deficit.max(failure.cpu_deficit);
        let caller = if failure.pending { "pending" } else { "scalar" };
        let loss = if failure.late { "late" } else { "early" };
        let mut value = json!({
            "kind": "row",
            "label": failure.label,
            "caller": caller,
            "loss": loss,
            "pending": failure.pending,
            "late": failure.late,
            "elapsed_ns": as_u64(failure.elapsed),
            "cpu_ns": as_u64(failure.cpu),
            "elapsed_deficit_ns": as_u64(failure.elapsed_deficit),
            "cpu_deficit_ns": as_u64(failure.cpu_deficit),
            "deficit_ns": as_u64(deficit)
        });
        if eval.occupancy_deficit > 0 {
            value["occupancy_deficit_ns"] = json!(as_u64(eval.occupancy_deficit));
        }
        value
    } else {
        json!({
            "kind": "occupancy",
            "occupancy_ns": as_u64(eval.occupancy),
            "occupancy_deficit_ns": as_u64(eval.occupancy_deficit),
            "deficit_ns": as_u64(eval.occupancy_deficit)
        })
    }
}

pub fn invert(rows: &[Row], rate: Option<u64>, packets: &[u64]) -> Inversion {
    let zero = resident_eval(rows, rate, packets, 0);
    let x_16000_fits = resident_eval(rows, rate, packets, RETAINED_STARTUP_NS).fits;
    if packets.is_empty() {
        if zero.fits {
            return Inversion {
                status: "diagnostic_no_reads",
                fits_at_zero: true,
                x_max: None,
                x_unbounded: true,
                x_16000_fits,
                checked_x: None,
                binding: None,
            };
        }
        return Inversion {
            status: "fail_at_zero",
            fits_at_zero: false,
            x_max: None,
            x_unbounded: false,
            x_16000_fits,
            checked_x: Some(0),
            binding: Some(binding(&zero)),
        };
    }
    if !zero.fits {
        return Inversion {
            status: "fail_at_zero",
            fits_at_zero: false,
            x_max: None,
            x_unbounded: false,
            x_16000_fits,
            checked_x: Some(0),
            binding: Some(binding(&zero)),
        };
    }
    let mut lo = 0u64;
    let mut hi = 1u64;
    while resident_eval(rows, rate, packets, hi).fits {
        if hi == u64::MAX {
            return Inversion {
                status: "unbounded_nonempty",
                fits_at_zero: true,
                x_max: None,
                x_unbounded: true,
                x_16000_fits,
                checked_x: None,
                binding: None,
            };
        }
        hi = hi.saturating_mul(2);
    }
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if resident_eval(rows, rate, packets, mid).fits {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let fail = resident_eval(rows, rate, packets, hi);
    Inversion {
        status: "fits",
        fits_at_zero: true,
        x_max: Some(lo),
        x_unbounded: false,
        x_16000_fits,
        checked_x: Some(hi),
        binding: Some(binding(&fail)),
    }
}

pub fn max_single_contact_at_x0(rows: &[Row], rate: Option<u64>) -> Option<u64> {
    let cap = WIRE_BYTES - TAG;
    let fits = |b: u64| resident_eval(rows, rate, &[b], 0).fits;
    if !fits(0) {
        return None;
    }
    if fits(cap) {
        return Some(cap);
    }
    let mut lo = 0u64;
    let mut hi = cap;
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(lo)
}
