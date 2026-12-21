use qoredb_goals::tournament::protection::{Pressure, pressure};

struct Form {
    peak_slots: u64,
    peak_second: u64,
    unpaid_slots: u64,
    first_refusal: Option<u64>,
    empty_after_stall: Option<u64>,
}

fn q_post(t: u64, a: u64, d: u64, s: u64) -> i128 {
    if t <= s {
        i128::from(t) * i128::from(a)
    } else {
        (i128::from(s) * i128::from(a) + i128::from(t - s) * (i128::from(a) - i128::from(d))).max(0)
    }
}

fn closed_form(a: u64, d: u64, s: u64, h: u64, c: u64) -> Form {
    assert!(a >= 1 && h <= 604_800 && s < h);
    let (ai, di, si, hi, ci) = (
        i128::from(a),
        i128::from(d),
        i128::from(s),
        i128::from(h),
        i128::from(c),
    );
    let peak = if ai > di {
        (si + 1) * ai + (hi - 1 - si) * (ai - di)
    } else {
        (si + 1) * ai
    };
    let peak_second = if ai > di { h } else { s + 1 };
    let first_refusal = if ci >= peak {
        None
    } else if s > 0 && ci < si * ai {
        Some(c / a + 1)
    } else if ci < (si + 1) * ai {
        Some(s + 1)
    } else {
        Some(s + 1 + (((ci - (si + 1) * ai) / (ai - di)) + 1) as u64)
    };
    let empty_after_stall = if ai < di {
        let num = si * ai;
        let den = di - ai;
        let k = if num == 0 { 0 } else { (num + den - 1) / den };
        let t = s + k.max(1) as u64;
        (t <= h).then_some(t)
    } else if ai == di && s == 0 {
        Some(1)
    } else {
        None
    };
    Form {
        peak_slots: peak as u64,
        peak_second,
        unpaid_slots: q_post(h, a, d, s) as u64,
        first_refusal,
        empty_after_stall,
    }
}

fn checked_pressure(a: u64, d: u64, s: u64, h: u64, c: u64) -> Pressure {
    let actual = pressure(a, d, s, h, c).unwrap();
    let expected = closed_form(a, d, s, h, c);
    let label = format!("a={a} d={d} s={s} h={h} c={c}");
    assert_eq!(actual.peak_slots, expected.peak_slots, "{label}");
    assert_eq!(actual.peak_second, expected.peak_second, "{label}");
    assert_eq!(actual.unpaid_slots, expected.unpaid_slots, "{label}");
    assert_eq!(actual.first_refusal, expected.first_refusal, "{label}");
    assert_eq!(
        actual.empty_after_stall, expected.empty_after_stall,
        "{label}"
    );
    actual
}

#[test]
fn pressure_matches_independent_closed_form_grid() {
    for &a in &[1u64, 7, 50, 1000] {
        for &d in &[0u64, 1, 6, 7, 8, 50, 60, u64::MAX] {
            for &s in &[0u64, 1, 2, 5, 11] {
                for &h in &[s + 1, s + 2, 12, 17] {
                    for &c in &[0u64, 1, 49, 50, 99, 100, 149, 150, 199, 1000, 1_000_000] {
                        checked_pressure(a, d, s, h, c);
                    }
                }
            }
        }
    }
}

#[test]
fn pressure_arrival_before_drain_stalls_and_debt() {
    let p = checked_pressure(50, 60, 2, 12, 150);
    assert_eq!(
        (
            p.peak_slots,
            p.peak_second,
            p.unpaid_slots,
            p.first_refusal,
            p.empty_after_stall
        ),
        (150, 3, 0, None, Some(12))
    );
    let p = checked_pressure(50, 60, 2, 12, 149);
    assert_eq!((p.first_refusal, p.unpaid_slots), (Some(3), 0));
    let p = checked_pressure(50, 40, 2, 12, 199);
    assert_eq!(
        (p.peak_slots, p.peak_second, p.unpaid_slots, p.first_refusal),
        (240, 12, 200, Some(8))
    );
    let p = checked_pressure(50, 10, 2, 12, 100);
    assert_eq!(
        (p.first_refusal, p.unpaid_slots, p.peak_slots),
        (Some(3), 500, 510)
    );
    let p = checked_pressure(50, 50, 2, 12, 149);
    assert_eq!(
        (p.peak_slots, p.peak_second, p.unpaid_slots, p.first_refusal),
        (150, 3, 100, Some(3))
    );
    let p = checked_pressure(50, 60, 0, 4, 50);
    assert_eq!(
        (
            p.peak_slots,
            p.peak_second,
            p.unpaid_slots,
            p.empty_after_stall
        ),
        (50, 1, 0, Some(1))
    );
    let p = checked_pressure(50, 50, 0, 4, 50);
    assert_eq!(
        (
            p.peak_slots,
            p.peak_second,
            p.unpaid_slots,
            p.empty_after_stall
        ),
        (50, 1, 0, Some(1))
    );
}

#[test]
fn pressure_exact_8_16gb_min_capacity_and_drain_neighbors() {
    const RATE: u64 = 12_563;
    const SLOT: u64 = 31_232;
    const HORIZON: u64 = 900;
    const STALL: u64 = 120;
    let min_drain = u64::try_from(
        (u128::from(RATE) * u128::from(HORIZON)).div_ceil(u128::from(HORIZON - STALL)),
    )
    .unwrap();
    assert_eq!(min_drain, 14_496);
    for k in [2u64, 4] {
        let arrivals = k * RATE;
        let drain = k * min_drain;
        for gb in [8u64, 16] {
            let gb_bytes = u128::from(gb) * 1_000_000_000;
            let nominal = u64::try_from(gb_bytes / u128::from(SLOT)).unwrap();
            assert!(u128::from(nominal) * u128::from(SLOT) <= gb_bytes);
            assert!(u128::from(nominal + 1) * u128::from(SLOT) > gb_bytes);
            let capacity = nominal * 4 / 5;
            let full_seconds = capacity / arrivals;
            let p = checked_pressure(arrivals, drain, STALL, HORIZON, capacity);
            assert_eq!(p.first_refusal, Some(full_seconds + 1), "gb={gb} k={k}");
            assert!((full_seconds + 1) * arrivals > capacity);
            assert!(full_seconds * arrivals <= capacity);
            assert!(full_seconds < STALL);
        }
        let slots = u64::try_from(
            (u128::from(STALL + 1) * u128::from(k) * u128::from(RATE) * 5).div_ceil(4),
        )
        .unwrap();
        let capacity = slots * 4 / 5;
        assert_eq!(capacity, (STALL + 1) * arrivals);
        let p = checked_pressure(arrivals, drain, STALL, HORIZON, capacity);
        assert_eq!(
            (
                p.first_refusal,
                p.peak_slots,
                p.peak_second,
                p.unpaid_slots,
                p.empty_after_stall
            ),
            (None, (STALL + 1) * arrivals, STALL + 1, 0, Some(HORIZON)),
            "min capacity k={k}"
        );
        let smaller = (slots - 1) * 4 / 5;
        let p = checked_pressure(arrivals, drain, STALL, HORIZON, smaller);
        assert_eq!(p.first_refusal, Some(STALL + 1), "smaller capacity k={k}");
        let slower = checked_pressure(arrivals, k * (min_drain - 1), STALL, HORIZON, capacity);
        assert_eq!(slower.unpaid_slots, 600 * k, "slower drain k={k}");
        assert_eq!(slower.empty_after_stall, None);
    }
}

#[test]
fn pressure_rejects_invalid_envelopes() {
    for (a, d, s, h, c) in [
        (0, 1, 1, 2, 1),
        (1_000_001, 1, 1, 2, 1),
        (1, 0, 0, 0, 1),
        (1, 0, 5, 5, 1),
        (1, 0, 0, 604_801, 1),
        (u64::MAX, 1, 1, 2, 1),
    ] {
        assert!(
            pressure(a, d, s, h, c).is_err(),
            "a={a} d={d} s={s} h={h} c={c}"
        );
    }
    assert_eq!(
        checked_pressure(1_000_000, 0, 0, 1, 1_000_000).first_refusal,
        None
    );
    assert_eq!(
        checked_pressure(1, 0, 0, 604_800, 604_800).peak_second,
        604_800
    );
}
