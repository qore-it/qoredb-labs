use qoredb_goals::canonical::sha256_hex;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{BufWriter, Write as _};
use std::path::Path;
use std::process::{Command, Output};

pub const CONTROLS: &[u8] = include_bytes!("../../../../docs/research/intervals-078-rows.json");
pub const CONTROLS_PIN: &str = "ee482c7d4e071e5c18d238de55f64e4dd25665b15eaf6ed91a298dcf5790cd08";
pub const SECOND: u64 = 1_000_000_000;
pub const RATE: u64 = 12_563;
pub const BUDGET: u64 = 800_000_000;
pub const OFFERED: u64 = 235_548;

#[derive(Clone, Debug, Deserialize)]
pub struct Row {
    pub label: String,
    pub late: bool,
    pub pending: bool,
    pub count: u64,
    pub budget_ns: u64,
    pub non_device_ns: u64,
    pub cpu_ns: u64,
}

pub fn rows() -> Vec<Row> {
    assert_eq!(sha256_hex(CONTROLS), CONTROLS_PIN);
    let mut rows: Vec<Row> = serde_json::from_slice(CONTROLS).unwrap();
    assert_eq!(rows.len(), 56);
    assert_eq!(rows.iter().map(|row| row.count).sum::<u64>(), 185_296);
    for pending in [false, true] {
        for late in [false, true] {
            rows.push(Row {
                label: "occupancy".into(),
                late,
                pending,
                count: RATE,
                budget_ns: BUDGET,
                non_device_ns: 0,
                cpu_ns: 0,
            });
        }
    }
    rows
}

fn claim(used: &mut BTreeSet<String>, label: &str) -> String {
    let hash = sha256_hex(format!("qoredb-intervals-078-synthetic-{label}").as_bytes());
    assert_ne!(hash, "0".repeat(64));
    assert!(used.insert(hash.clone()), "duplicate hash for {label}");
    hash
}

pub fn inventory_bytes() -> Vec<u8> {
    let mut used = BTreeSet::new();
    let mut root = serde_json::Map::new();
    root.insert("schema".into(), json!("qoredb-goals/interval-inventory/v1"));
    root.insert("source".into(), json!("synthetic"));
    root.insert("controls_sha256".into(), json!(CONTROLS_PIN));
    root.insert("queue_depth".into(), json!(4));
    root.insert("link_gbps".into(), json!(100));
    let mut devices = Vec::new();
    for index in 0..3 {
        let mut device = serde_json::Map::new();
        for field in ["id", "hardware", "firmware", "power", "controller"] {
            device.insert(
                field.into(),
                json!(claim(&mut used, &format!("device-{index}-{field}"))),
            );
        }
        devices.push(Value::Object(device));
    }
    root.insert("devices".into(), Value::Array(devices));
    root.insert("shared_intervals".into(), json!(vec![[0u32; 3]; 60]));
    for field in [
        "capture",
        "runner",
        "binary",
        "clock",
        "command",
        "routing",
        "placement",
        "fencing",
        "retention",
        "shared_load",
        "budget",
        "authorization",
    ] {
        root.insert(
            field.into(),
            json!(claim(&mut used, &format!("setup-{field}"))),
        );
    }
    assert_eq!(used.len(), 27);
    assert!(!used.contains(CONTROLS_PIN));
    serde_json::to_vec(&Value::Object(root)).unwrap()
}

pub fn push_offer(
    line: &mut String,
    inventory_pin: &str,
    row: usize,
    window: &Row,
    seq: u64,
    until_override: Option<u64>,
) {
    line.clear();
    let offered = seq * SECOND / window.count;
    let missing = 1 + (row as u64 + seq) % 2;
    let replies = 7u64 ^ (1u64 << missing);
    let due = (seq + 1).is_multiple_of(3) || seq + 1 == window.count;
    let vote_bytes = if window.label.starts_with("steady:")
        || matches!(window.label.as_str(), "Guarded:1" | "Guarded:2")
    {
        24_576
    } else {
        28_672
    };
    let until = until_override.unwrap_or(if due {
        offered + 3_007
    } else {
        offered + 2_005
    });
    let h_issue = offered + 2;
    let h_end = h_issue + 1_000;
    let choice = h_end + 1;
    let v_issue = choice + 2;
    let v_end = v_issue + 1_000;
    let close_issue = v_end + 2;
    let close_end = close_issue + 1_000;
    line.push_str("{\"inventory_sha256\":\"");
    line.push_str(inventory_pin);
    write!(
        line,
        "\",\"source\":\"synthetic\",\"row\":{row},\"label\":\""
    )
    .unwrap();
    line.push_str(&window.label);
    write!(
        line,
        "\",\"pending\":{},\"late\":{},\"seq\":{seq},\"offered_ns\":{offered},\"until_ns\":{until},\"cpu_ns\":1000,\"missing\":{missing},\"replies\":{replies},\"status\":\"ack\",\"predecessor\":[30720,{h_issue},{h_issue},{h_end}],\"choice_ns\":{choice},\"votes\":[",
        window.pending, window.late
    )
    .unwrap();
    for slot in 0..3 {
        if slot != 0 {
            line.push(',');
        }
        let present = replies & (1u64 << slot) != 0 || (slot == missing as usize && window.late);
        if present {
            write!(line, "[{vote_bytes},{v_issue},{v_issue},{v_end}]").unwrap();
        } else {
            line.push_str("null");
        }
    }
    line.push_str("],\"terminal\":");
    if due {
        write!(line, "[2048,{close_issue},{close_issue},{close_end}]").unwrap();
    } else {
        line.push_str("null");
    }
    line.push_str("}\n");
}

pub fn offer_line(
    inventory_pin: &str,
    row: usize,
    window: &Row,
    seq: u64,
    until_override: Option<u64>,
) -> Vec<u8> {
    let mut line = String::with_capacity(512);
    push_offer(&mut line, inventory_pin, row, window, seq, until_override);
    line.into_bytes()
}

pub struct WrittenTrace {
    pub pin: String,
    pub bytes: u64,
    pub first_line: usize,
}

pub enum Trial {
    Fit,
    Late,
    Lost,
}

pub fn sweep(path: &Path, inventory_pin: &str, trial: Trial) -> WrittenTrace {
    let rows = rows();
    assert_eq!(rows.iter().map(|row| row.count).sum::<u64>(), OFFERED);
    let file = File::create(path).unwrap();
    let mut writer = BufWriter::with_capacity(1 << 20, file);
    let mut hash = Sha256::new();
    let mut line = String::with_capacity(512);
    let mut bytes = 0u64;
    let mut lines = 0u64;
    let mut first_line = 0usize;
    for (row, window) in rows.iter().enumerate() {
        for seq in 0..window.count {
            let delay = (row == 0 && matches!(trial, Trial::Late)).then_some(120_833);
            push_offer(&mut line, inventory_pin, row, window, seq, delay);
            if row < 2 && matches!(trial, Trial::Lost) {
                let mut record: Value = serde_json::from_str(&line).unwrap();
                record["status"] = json!(if row == 0 { "refused" } else { "incomplete" });
                record["replies"] = json!(0);
                record["votes"] = json!([null, null, null]);
                record["terminal"] = Value::Null;
                line = serde_json::to_string(&record).unwrap();
                line.push('\n');
            }
            if row == 0 && seq == 0 {
                first_line = line.len();
            }
            hash.update(line.as_bytes());
            writer.write_all(line.as_bytes()).unwrap();
            bytes += line.len() as u64;
            lines += 1;
        }
    }
    writer.flush().unwrap();
    drop(writer);
    assert_eq!(lines, OFFERED);
    assert!(bytes < 320 << 20, "synthetic trace exceeded scratch limit");
    let mut pin = String::with_capacity(64);
    for byte in hash.finalize().as_slice() {
        write!(pin, "{byte:02x}").unwrap();
    }
    WrittenTrace {
        pin,
        bytes,
        first_line,
    }
}

pub fn verify_cli(inventory: &Path, inventory_pin: &str, trace: &Path, trace_pin: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
        .args(["verify-intervals", "--inventory"])
        .arg(inventory)
        .arg("--inventory-sha256")
        .arg(inventory_pin)
        .arg("--trace")
        .arg(trace)
        .arg("--trace-sha256")
        .arg(trace_pin)
        .arg("--json")
        .output()
        .unwrap()
}

pub fn write_trace(path: &Path, bytes: &[u8]) -> String {
    fs::write(path, bytes).unwrap();
    sha256_hex(bytes)
}
