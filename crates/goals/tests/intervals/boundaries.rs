use crate::support::{BUDGET, CONTROLS, CONTROLS_PIN, OFFERED, RATE, SECOND, rows};
use qoredb_goals::canonical::sha256_hex;

#[test]
fn control_rows_offered_load_and_endpoint_boundaries_are_exact() {
    assert_eq!(sha256_hex(CONTROLS), CONTROLS_PIN);
    let rows = rows();
    assert_eq!(rows.len(), 60);
    assert_eq!(rows.iter().map(|row| row.count).sum::<u64>(), OFFERED);
    assert_eq!(rows[0].label, "Open:0");
    assert!(!rows[0].pending && !rows[0].late);
    assert_eq!(
        (rows[4].label.as_str(), rows[4].budget_ns),
        ("Guarded:1", 75_520)
    );
    assert_eq!(
        (rows[56].label.as_str(), rows[56].pending, rows[56].late),
        ("occupancy", false, false)
    );
    assert_eq!(
        (rows[57].label.as_str(), rows[57].pending, rows[57].late),
        ("occupancy", false, true)
    );
    assert_eq!(
        (rows[58].label.as_str(), rows[58].pending, rows[58].late),
        ("occupancy", true, false)
    );
    assert_eq!(
        (rows[59].label.as_str(), rows[59].pending, rows[59].late),
        ("occupancy", true, true)
    );
    for row in &rows[56..] {
        assert_eq!(row.label, "occupancy");
        assert_eq!(row.count, RATE);
        assert_eq!(row.budget_ns, BUDGET);
        assert_eq!((row.non_device_ns, row.cpu_ns), (0, 0));
    }

    let steady = rows
        .iter()
        .find(|row| row.label == "steady:0:1000" && !row.pending && !row.late)
        .unwrap();
    assert_eq!(steady.count, 12_563);
    assert_eq!(steady.budget_ns, 800_000_000);
    assert_eq!(SECOND / steady.count, 79_598);
    assert_eq!(SECOND % steady.count, 10_326);
    let last = (steady.count - 1) * SECOND / steady.count;
    assert_eq!(last, 999_920_401);
    assert_eq!(SECOND - last, 79_599);
    assert!(last < SECOND);

    let due = (0..steady.count)
        .filter(|seq| (seq + 1).is_multiple_of(3) || seq + 1 == steady.count)
        .count() as u64;
    assert_eq!(due, 4_188);
    assert_eq!(steady.count * 2 + due, 29_314);
    assert_eq!(steady.count * (30_720 + 28_672) + due * 2_048, 754_718_720);

    let prior = (rows[0].count + rows[0].count.div_ceil(3)) * 1_000;
    assert_eq!(prior, 2_000);
    let elapsed = rows[0].non_device_ns - prior + 3_000;
    assert_eq!(elapsed, 48_098);
    assert_eq!(rows[0].budget_ns - elapsed, 72_734);
    assert_eq!(120_833 - rows[0].budget_ns, 1);
    assert_eq!(rows[0].cpu_ns, 67_499);
}
