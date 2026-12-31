use super::{Sample, summarize};
use serde_json::json;

type Mutation = (&'static str, fn(&mut Sample));

fn clean(at_us: i64) -> Sample {
    Sample {
        at_us,
        cpu_total: 1_000_000,
        cpu_busy: 100_000,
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
        run_ns: 0,
        wait_ns: 0,
    }
}

fn series(times: &[i64]) -> Vec<Sample> {
    times
        .iter()
        .enumerate()
        .map(|(step, at)| {
            let step = step as u64;
            let mut sample = clean(*at);
            sample.cpu_total += step * 1000;
            sample.cpu_busy += step * 100;
            sample.run_ns = step * 1_000_000;
            sample.wait_ns = step * 500_000;
            sample
        })
        .collect()
}

#[test]
fn accounts_exact_bracketing_slice_and_boundary_thresholds() {
    let mut before = clean(-100_000);
    before.cpu_total = 900_000;
    before.cpu_busy = 90_000;

    let first = Sample {
        avail_kib: 500_000,
        dirty_kib: 10,
        writeback_kib: 20,
        dev_writes: 100,
        dev_write_ms: 1000,
        dev_busy_ms: 5000,
        dev_weighted_ms: 5500,
        dev_inflight: 1,
        run_ns: 1_000_000,
        wait_ns: 2_000_000,
        ..clean(0)
    };
    let mut middle = first.clone();
    middle.at_us = 50_000;
    middle.cpu_total += 500;
    middle.cpu_busy += 100;
    middle.cpu_some_us = 5000;
    middle.io_some_us = 2000;
    middle.io_full_us = 500;
    middle.memory_some_us = 500;
    middle.avail_kib = 490_000;
    middle.dirty_kib = 20;
    middle.writeback_kib = 30;
    middle.dev_writes += 4;
    middle.dev_write_ms += 12;
    middle.dev_busy_ms += 10;
    middle.dev_weighted_ms += 14;
    middle.dev_inflight = 2;
    middle.run_ns += 25_000_000;
    middle.wait_ns += 5_000_000;

    let mut last = middle.clone();
    last.at_us = 100_000;
    last.cpu_total += 500;
    last.cpu_busy += 100;
    last.cpu_some_us = 10_000;
    last.io_some_us = 5000;
    last.io_full_us = 1000;
    last.memory_some_us = 1000;
    last.avail_kib = 480_000;
    last.dirty_kib = 30;
    last.writeback_kib = 40;
    last.dev_writes += 4;
    last.dev_write_ms += 12;
    last.dev_busy_ms += 10;
    last.dev_weighted_ms += 14;
    last.dev_inflight = 4;
    last.run_ns += 25_000_000;
    last.wait_ns += 5_000_000;

    let mut after = last.clone();
    after.at_us = 200_000;
    after.cpu_total += 1000;
    after.cpu_busy += 1000;
    after.avail_kib = 1000;
    after.dirty_kib = 9999;

    let value = summarize(&[before, first, middle, last, after], 0, 100_000).unwrap();
    assert_eq!(value["valid"], json!(true));
    assert_eq!(value["low"], json!(true));
    assert_eq!(value["elapsed_us"], json!(100_000));
    assert_eq!(value["max_gap_us"], json!(50_000));
    assert_eq!(value["cpu_busy_permille"], json!(200));
    assert_eq!(value["cpu_some_us"], json!(10_000));
    assert_eq!(value["io_some_us"], json!(5000));
    assert_eq!(value["io_full_us"], json!(1000));
    assert_eq!(value["memory_some_us"], json!(1000));
    assert_eq!(value["min_available_kib"], json!(480_000));
    assert_eq!(value["max_dirty_kib"], json!(30));
    assert_eq!(value["max_writeback_kib"], json!(40));
    assert_eq!(value["disk_busy_permille"], json!(200));
    assert_eq!(value["disk_writes"], json!(8));
    assert_eq!(value["write_ms"], json!(24));
    assert_eq!(value["max_inflight"], json!(4));
    assert_eq!(value["disk_weighted_ms"], json!(28));
    assert_eq!(value["writer_run_us"], json!(50_000));
    assert_eq!(value["sched_wait_us"], json!(10_000));
    assert_eq!(value["write_response_us"], json!(3000));
    assert_eq!(value["avg_inflight_milli"], json!(280));
}

#[test]
fn refuses_missing_coverage_bad_intervals_and_unsorted_times() {
    let pair = series(&[0, 100_000]);
    for (samples, from, to, reason) in [
        (vec![pair[0].clone()], 0, 100, "fewer than two samples"),
        (pair.clone(), -1, 50_000, "missing sample at or before from"),
        (pair.clone(), 0, 100_001, "missing sample at or after to"),
        (pair.clone(), 100_000, 0, "invalid observation interval"),
        (pair.clone(), 50_000, 50_000, "invalid observation interval"),
        (
            vec![pair[1].clone(), pair[0].clone()],
            0,
            100_000,
            "sample times not strictly increasing",
        ),
        (
            vec![pair[0].clone(), pair[0].clone()],
            0,
            100_000,
            "sample times not strictly increasing",
        ),
    ] {
        let value = summarize(&samples, from, to).unwrap();
        assert_eq!(value["valid"], json!(false));
        assert_eq!(value["low"], json!(false));
        assert_eq!(value["reason"], json!(reason));
        assert!(value.get("elapsed_us").is_none());
        assert!(value.get("disk_writes").is_none());
    }
    let negative = summarize(&series(&[-200_000, -100_000]), -200_000, -100_000).unwrap();
    assert_eq!(negative["valid"], json!(true));
    assert_eq!(negative["elapsed_us"], json!(100_000));
}

#[test]
fn refuses_gaps_above_250ms_and_allows_exact_boundary() {
    let exact = summarize(&series(&[0, 250_000]), 0, 250_000).unwrap();
    assert_eq!(exact["valid"], json!(true));
    assert_eq!(exact["max_gap_us"], json!(250_000));

    let over = summarize(&series(&[0, 250_001]), 0, 250_001).unwrap();
    assert_eq!(over["valid"], json!(false));
    assert_eq!(over["low"], json!(false));
    assert_eq!(over["reason"], json!("sample gap exceeds 250 ms"));

    let middle = summarize(&series(&[0, 100_000, 400_000]), 0, 400_000).unwrap();
    assert_eq!(middle["valid"], json!(false));
    assert_eq!(middle["reason"], json!("sample gap exceeds 250 ms"));
}

#[test]
fn refuses_any_required_counter_reset() {
    let first = Sample {
        cpu_total: 1_000_000,
        cpu_busy: 100_000,
        cpu_some_us: 1000,
        io_some_us: 1000,
        io_full_us: 1000,
        memory_some_us: 1000,
        dev_writes: 10,
        dev_write_ms: 100,
        dev_busy_ms: 50,
        dev_weighted_ms: 60,
        run_ns: 1_000_000,
        wait_ns: 1_000_000,
        ..clean(0)
    };
    let mut last = first.clone();
    last.at_us = 100_000;
    last.cpu_total += 1000;
    last.cpu_busy += 100;
    last.cpu_some_us += 10;
    last.io_some_us += 10;
    last.io_full_us += 10;
    last.memory_some_us += 10;
    last.dev_writes += 1;
    last.dev_write_ms += 1;
    last.dev_busy_ms += 1;
    last.dev_weighted_ms += 1;
    last.run_ns += 1000;
    last.wait_ns += 1000;
    let resets: [Mutation; 12] = [
        ("cpu_total", |s| s.cpu_total = 0),
        ("cpu_busy", |s| s.cpu_busy = 0),
        ("cpu_some_us", |s| s.cpu_some_us = 0),
        ("io_some_us", |s| s.io_some_us = 0),
        ("io_full_us", |s| s.io_full_us = 0),
        ("memory_some_us", |s| s.memory_some_us = 0),
        ("dev_writes", |s| s.dev_writes = 0),
        ("dev_write_ms", |s| s.dev_write_ms = 0),
        ("dev_busy_ms", |s| s.dev_busy_ms = 0),
        ("dev_weighted_ms", |s| s.dev_weighted_ms = 0),
        ("run_ns", |s| s.run_ns = 0),
        ("wait_ns", |s| s.wait_ns = 0),
    ];
    for (name, reset) in resets {
        let mut broken = last.clone();
        reset(&mut broken);
        let value = summarize(&[first.clone(), broken], 0, 100_000).unwrap();
        assert_eq!(value["valid"], json!(false), "{name}");
        assert_eq!(value["low"], json!(false), "{name}");
        let reason = value["reason"].as_str().unwrap();
        assert!(reason.contains("counter reset"), "{name}: {reason}");
        assert!(reason.contains(name), "{name}: {reason}");
    }
}

#[test]
fn refuses_zero_cpu_delta_and_reports_threshold_misses_as_ambient() {
    let first = series(&[0])[0].clone();
    let mut last = first.clone();
    last.at_us = 100_000;
    last.cpu_total += 1000;
    last.cpu_busy += 100;
    let zero = summarize(
        &[first.clone(), {
            let mut same = last.clone();
            same.cpu_total = first.cpu_total;
            same.cpu_busy = first.cpu_busy;
            same
        }],
        0,
        100_000,
    )
    .unwrap();
    assert_eq!(zero["valid"], json!(false));
    assert_eq!(zero["reason"], json!("zero CPU time delta"));

    let misses: [Mutation; 5] = [
        ("cpu_busy", |s| s.cpu_busy += 101),
        ("cpu_some", |s| s.cpu_some_us = 10_001),
        ("memory_some", |s| s.memory_some_us = 1001),
        ("io_full", |s| s.io_full_us = 1001),
        ("disk_busy", |s| {
            s.dev_busy_ms = 21;
            s.dev_weighted_ms = 21;
        }),
    ];
    for (name, alter) in misses {
        let mut over = last.clone();
        alter(&mut over);
        let value = summarize(&[first.clone(), over], 0, 100_000).unwrap();
        assert_eq!(value["valid"], json!(true), "{name}");
        assert_eq!(value["low"], json!(false), "{name}");
    }
    let base = summarize(&[first, last], 0, 100_000).unwrap();
    assert_eq!(base["valid"], json!(true));
    assert_eq!(base["low"], json!(true));
    assert_eq!(base["write_response_us"], json!(null));
    assert!(base["avg_inflight_milli"].is_u64());
}
