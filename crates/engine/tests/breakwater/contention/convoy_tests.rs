use super::super::super::host::Sample;
use super::super::{PERIOD_NS, SIDE_US, Timeline};
use serde_json::{Value, json};

const BLOCKS: u64 = 4;

fn samples() -> Vec<Sample> {
    let mut samples = Vec::new();
    for (step, at) in (-1_200_000i64..=650_000).step_by(50_000).enumerate() {
        let step = step as u64;
        samples.push(Sample {
            at_us: at,
            cpu_total: 1_000_000 + step * 100_000,
            cpu_busy: 100_000 + step * 10_000,
            cpu_some_us: 0,
            io_some_us: 0,
            io_full_us: 0,
            memory_some_us: 0,
            avail_kib: 500_000,
            dirty_kib: 0,
            writeback_kib: 0,
            dev_writes: 0,
            dev_write_ms: 0,
            dev_busy_ms: 0,
            dev_weighted_ms: 0,
            dev_inflight: 0,
            run_ns: step * 1_000_000,
            wait_ns: step * 500_000,
        });
    }
    samples
}

fn receipts(slots: u64) -> Vec<(u64, u64)> {
    (0..slots).map(|slot| (slot, slot * SIDE_US + 1)).collect()
}

fn timeline_case(mode: &str) -> (Timeline, Value) {
    let service = 1_000_000;
    let mut groups = Vec::new();
    let mut sources: Vec<[u64; 2]> = Vec::new();
    let mut replies = Vec::new();
    let mut wait = Vec::new();
    let mut issued = 0u64;
    let mut service_total = 0u64;
    let mut ordinary = 0u64;
    let mut last = 0u64;
    let mut peak = 0u64;
    let starts = [1u64, 5, 6, 8];
    let widths = [4u64, 1, 2, 1];
    let source_counts = [1usize, 1, 2, 1];
    for block in 0..BLOCKS {
        for slot in 0..4 {
            let first = block * 8 + starts[slot];
            let width = widths[slot];
            let due = (issued + width - 1) * PERIOD_NS;
            let start = due;
            let end = start + service;
            groups.push([first, start, end]);
            service_total += end - start;
            let count = source_counts[slot];
            let mut before = start;
            for part in 0..count {
                let a = before;
                let b = if part + 1 == count {
                    end
                } else {
                    a + (end - start) / count as u64
                };
                sources.push([a, b]);
                ordinary += b - a;
                before = b;
            }
            for _ in 0..width {
                let due = issued * PERIOD_NS;
                let active = replies.len() + 1 - replies.partition_point(|&at| at <= due);
                peak = peak.max(active as u64);
                replies.push(end);
                wait.push(end - due);
                issued += 1;
            }
            last = end;
        }
    }
    let offers = BLOCKS * 8;
    assert_eq!(issued, offers);
    wait.sort_unstable();
    let row = json!({
        "mode": mode,
        "service_ns": service_total,
        "copy_start_ns": 0,
        "completion_ns": 600_000_000u64,
        "max_callers": peak,
        "clock": {
            "offers": offers,
            "ordinary_us": ordinary / 1000,
            "span_us": last / 1000,
            "scheduled_p99_us": wait[(offers as usize * 99).div_ceil(100) - 1] / 1000,
            "replies": replies.partition_point(|&at| at <= offers * PERIOD_NS),
        },
    });
    let timeline = Timeline {
        protocol: "convoy".to_owned(),
        index: 0,
        busy: true,
        mode: mode.to_owned(),
        samples: samples(),
        receipts: receipts(offers * 2),
        sources,
        groups,
        receiver: [550_000_000, 560_000_000, 570_000_000, 580_000_000],
    };
    (timeline, row)
}

fn rejected(timeline: &Timeline, row: &Value) {
    assert!(timeline.analyze_convoy(row).is_err());
}

#[test]
fn convoy_small_timeline_has_exact_metrics_and_schema() {
    let (timeline, row) = timeline_case("Paced");
    let report = timeline.analyze_convoy(&row).unwrap();
    assert_eq!(report["slots"], 64);
    assert_eq!(report["credited"], 64);
    assert_eq!(report["late"], 0);
    assert_eq!(report["bins"], json!([8, 8, 8, 8, 8, 8, 8, 8]));
    assert_eq!(report["valid"], true);
    assert_eq!(report["admissible"], true);
    assert_eq!(report["low_entry"], true);
    assert_eq!(report["entry"]["valid"], true);
    assert_eq!(report["window"]["valid"], true);
    assert_eq!(report["full_interval"]["valid"], true);
    assert_eq!(report["peak_host"]["valid"], true);
    assert_eq!(report["stalls100"], 0);
    assert_eq!(report["stalls128"], 0);
    assert_eq!(report["sync_stalls"], 0);
    assert_eq!(report["source_in_sync_ns"], 0);
    assert_eq!(report["peak_slot"], 20);
    assert_eq!(report["peak_ns"], json!(timeline.sources[19]));
    assert_eq!(report["peak_in_sync_ns"], 0);
    assert_eq!(
        report["receiver_ns"],
        json!([550000000u64, 560000000, 570000000, 580000000])
    );
    assert_eq!(report["sync_ns"], 10_000_000);
    assert_eq!(report["publication_ns"], 10_000_000);
    assert_eq!(report["manifest_tail_ns"], 20_000_000);
    assert_eq!(report["mode"], "Paced");
    assert_eq!(report["busy"], true);
    assert_eq!(report["delivered"], true);
    assert_eq!(report.as_object().unwrap().len(), 26);
    assert!(timeline.analyze(&row).is_err());
}

#[test]
fn convoy_timeline_delivered_requires_real_receipts() {
    let (mut timeline, row) = timeline_case("Paced");
    timeline.receipts.clear();
    let report = timeline.analyze_convoy(&row).unwrap();
    assert_eq!(report["delivered"], false);
    assert_eq!(report["admissible"], false);
    assert_eq!(report["credited"], 0);
    assert_eq!(report["bins"], json!([0, 0, 0, 0, 0, 0, 0, 0]));
}

#[test]
fn malformed_convoy_timeline_is_rejected() {
    let (mut timeline, row) = timeline_case("Paced");
    timeline.sources.pop();
    rejected(&timeline, &row);

    let (mut timeline, row) = timeline_case("Paced");
    timeline.groups.pop();
    rejected(&timeline, &row);

    let (mut timeline, row) = timeline_case("Paced");
    timeline.groups[0][0] += 1;
    rejected(&timeline, &row);

    let (mut timeline, row) = timeline_case("Paced");
    timeline.groups[0][1] -= 1;
    rejected(&timeline, &row);

    let (mut timeline, row) = timeline_case("Paced");
    timeline.groups[4][1] = timeline.groups[3][2] - 1;
    rejected(&timeline, &row);

    let (mut timeline, row) = timeline_case("Paced");
    timeline.sources[0][1] += 1;
    rejected(&timeline, &row);

    let (mut timeline, row) = timeline_case("Paced");
    timeline.sources[3][0] = timeline.sources[2][0];
    rejected(&timeline, &row);

    let (timeline, mut row) = timeline_case("Paced");
    row["service_ns"] = json!(row["service_ns"].as_u64().unwrap() + 1);
    rejected(&timeline, &row);

    let (timeline, mut row) = timeline_case("Paced");
    row["clock"]["offers"] = json!(31);
    rejected(&timeline, &row);

    let (timeline, mut row) = timeline_case("Paced");
    row["clock"]["ordinary_us"] = json!(row["clock"]["ordinary_us"].as_u64().unwrap() + 1);
    rejected(&timeline, &row);

    let (timeline, mut row) = timeline_case("Paced");
    row["clock"]["span_us"] = json!(row["clock"]["span_us"].as_u64().unwrap() - 1);
    rejected(&timeline, &row);

    let (timeline, mut row) = timeline_case("Paced");
    row["max_callers"] = json!(row["max_callers"].as_u64().unwrap() + 1);
    rejected(&timeline, &row);

    let (timeline, mut row) = timeline_case("Paced");
    row["clock"]["scheduled_p99_us"] =
        json!(row["clock"]["scheduled_p99_us"].as_u64().unwrap() + 1);
    rejected(&timeline, &row);

    let (timeline, mut row) = timeline_case("Paced");
    row["clock"]["replies"] = json!(row["clock"]["replies"].as_u64().unwrap() - 1);
    rejected(&timeline, &row);

    let (mut timeline, row) = timeline_case("Paced");
    timeline.busy = false;
    rejected(&timeline, &row);

    let (mut timeline, row) = timeline_case("Paced");
    timeline.receipts[1].1 = SIDE_US - 1;
    rejected(&timeline, &row);

    let (mut timeline, row) = timeline_case("Paced");
    timeline.receipts.swap(0, 1);
    rejected(&timeline, &row);

    let (timeline, mut row) = timeline_case("Paced");
    row["completion_ns"] = json!(579_000_000);
    rejected(&timeline, &row);

    let (mut timeline, row) = timeline_case("Paced");
    timeline.receiver = [550_000_000, 560_000_000, 550_000_000, 580_000_000];
    rejected(&timeline, &row);

    let (timeline, mut row) = timeline_case("Paced");
    row["copy_start_ns"] = json!(551_000_000);
    rejected(&timeline, &row);

    let (timeline, mut row) = timeline_case("Paced");
    row["mode"] = json!("Alone");
    rejected(&timeline, &row);

    let (mut timeline, mut row) = timeline_case("Paced");
    timeline.mode = "Other".to_owned();
    row["mode"] = json!("Other");
    rejected(&timeline, &row);

    let (mut timeline, mut row) = timeline_case("Alone");
    timeline.receiver[0] = 511_000_000;
    row["mode"] = json!("Alone");
    rejected(&timeline, &row);

    let (timeline, row) = timeline_case("Alone");
    assert!(timeline.analyze_convoy(&row).is_ok());
}
