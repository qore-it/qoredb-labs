use super::super::{MAX_AGE_NS, SYNC_BYTES, Walk};
use super::tests::{build_groups, commit_marks, scheduled};
use serde_json::json;

#[test]
fn convoy_scale_schedule_counts_and_accounting_are_exact() {
    let (groups, service) = build_groups(512, 100_000);
    let writes = scheduled(&groups);
    assert_eq!(writes.len(), 2_112);
    assert_eq!(writes.len() - 512, 1_600);
    assert_eq!(512 * 4 - 1_600, 448);
    let commits = commit_marks(&writes, 25_000);
    assert_eq!(commits.first().unwrap()[0], 25_001);
    assert_eq!(commits.last().unwrap()[0], 27_112);
    let write_bytes: Vec<u64> = writes.iter().map(|&(_, bytes)| bytes).collect();
    let new_bytes: u64 = write_bytes.iter().sum();
    assert_eq!(new_bytes, 1_206_313);
    let mut pages = Vec::new();
    let mut cursor = 24_936u64;
    for index in 0..8u64 {
        let start = index * 8_000_000;
        let through = cursor + 8;
        pages.push([
            start,
            start + 1_000_000,
            25_000,
            cursor,
            through,
            32,
            32_000_000,
            32_000_000,
        ]);
        cursor = through;
    }
    assert_eq!(cursor, 25_000);
    for batch in 0..(writes.len() / 32) {
        let first = batch * 32;
        let last = first + 32;
        let start = commits[last - 1][1];
        let target = commits[last - 1][0];
        let logical: u64 = write_bytes[first..last].iter().sum();
        pages.push([
            start,
            start + 1_000_000,
            target,
            cursor,
            target,
            64,
            logical,
            32_768,
        ]);
        cursor = target;
    }
    assert_eq!(cursor, 27_112);
    assert_eq!(pages.len(), 74);
    let copy_bytes = 26_844_598_272u64;
    let steps: Vec<[u64; 3]> = (1..=400u64)
        .map(|index| {
            let start = (index - 1) * 50_000_000;
            [index * SYNC_BYTES, start, start + 1_000_000]
        })
        .collect();
    let walk = Walk {
        lane: "Separate".to_owned(),
        initial: 25_000,
        seed: 64,
        warm_ns: 30_000_000_000,
        warm_pages: 3_117,
        warm_events: 99_744,
        warm_bytes: 99_744_000_000,
        commits,
        pages,
        steps,
    };
    let row = json!({
        "logical": 25_000 * 4_000_000 + new_bytes,
        "service_ns": service,
        "copy_start_ns": 0,
        "completion_ns": 60_000_000_000u64,
        "copy_bytes": copy_bytes,
        "head": 27_112,
        "events": 25_000 * 4 + 1_600 * 2 + 512 * 2,
    });
    let report = walk.analyze_convoy(&groups, &row).unwrap();
    assert_eq!(report["audit_met"], true);
    assert_eq!(report["end_debt"], 0);
    assert_eq!(report["live_debt"], 0);
    assert_eq!(report["peak_lag"], 64);
    assert_eq!(report["through"], 27_112);
    assert_eq!(report["pages"], 74);
    assert_eq!(report["audit_ns"], 74_000_000);
    assert_eq!(report["occupancy_ns"], service);
    assert_eq!(report["steps"], 400);
    assert_eq!(report["step_ns"], 400_000_000);
    assert_eq!(report["max_step_ns"], 1_000_000);
    assert_eq!(report["drain_ns"], 0);
    assert_eq!(report["horizon_ns"], 65_536_000_000u64);
    assert_eq!(report["full_head"], 27_112);
    assert_eq!(report["live_head"], 27_112);
    assert_eq!(report["applied_head"], 27_112);
    assert_eq!(report["credited_pages"], 74);
    assert_eq!(report["late_pages"], 0);
    assert_eq!(report["events"], 4_480);
    assert_eq!(report["logical_bytes"], 256_000_000 + new_bytes);
    assert_eq!(report["decoded_bytes"], 258_162_688);
    assert_eq!(report["copy_bytes"], copy_bytes);
    let age = report["max_age_ns"].as_u64().unwrap();
    assert!(age > 0 && age < MAX_AGE_NS);
}
