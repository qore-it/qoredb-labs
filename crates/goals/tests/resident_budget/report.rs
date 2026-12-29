use crate::model::{
    self, BUDGET_NS, H_TRANSFER_CPU, H_TRANSFER_ELAPSED, H_VERIFY_PASS_BYTES, HOT_BASE_BYTES,
    HOT_LIMIT_BYTES, PACKETS, PROTOCOL_PIN, RATES, RECEIVE_WORKSPACE_REUSED_BYTES,
    RETAINED_STARTUP_NS, ROWS_PIN, TAG, WIRE_BYTES,
};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};

pub fn run(rows_bytes: &[u8], protocol_bytes: &[u8]) -> Value {
    let protocol_pin = sha256_hex(protocol_bytes);
    let rows_pin = sha256_hex(rows_bytes);
    assert_eq!(protocol_pin, PROTOCOL_PIN, "resident protocol pin changed");
    assert_eq!(rows_pin, ROWS_PIN, "pinned D076 row pin changed");
    assert!(
        model::parse_rows(rows_bytes, PROTOCOL_PIN).is_err(),
        "changed pin must be refused"
    );
    let rows = model::parse_rows(rows_bytes, ROWS_PIN).expect("pinned rows parse");
    assert_eq!(rows.len(), 56);

    // Extreme values must saturate/fail without panicking under overflow checks.
    let extreme_e = model::resident_eval(&rows, None, &[u64::MAX], u64::MAX);
    assert!(!extreme_e.fits, "extreme resident x must not fit");
    let extreme_d = model::direct_eval(&rows, Some(1), u64::MAX);
    assert!(!extreme_d.fits, "extreme direct startup must not fit");

    let mut direct_rates = Vec::new();
    let mut direct_limits_seen = Vec::new();
    for rate in RATES {
        let (limit, foreground, device) = model::direct_limits(&rows, rate);
        let checked = limit.map_or(0, |t| t + 1);
        let at_zero = model::direct_eval(&rows, rate, 0).fits;
        let at_16000 = model::direct_eval(&rows, rate, RETAINED_STARTUP_NS).fits;
        let checked_eval = model::direct_eval(&rows, rate, checked);
        if let Some(t) = limit {
            assert!(model::direct_eval(&rows, rate, t).fits);
            assert!(!model::direct_eval(&rows, rate, t + 1).fits);
        } else {
            assert!(!model::direct_eval(&rows, rate, 0).fits);
        }
        assert!(!at_16000, "direct rate {rate:?} must reject 16 us");
        let device_busy =
            limit.map(|t| model::as_u64(model::direct_eval(&rows, rate, t).occupancy));
        let next_device_busy = model::as_u64(checked_eval.occupancy);
        let failed = model::binding(&checked_eval);
        direct_limits_seen.push(limit);
        direct_rates.push(json!({
            "rate": rate,
            "limit_ns": limit,
            "foreground_ns": foreground,
            "device_ns": device,
            "at_zero": at_zero,
            "at_16000": at_16000,
            "checked_ns": checked,
            "device_busy_ns": device_busy,
            "next_device_busy_ns": next_device_busy,
            "binding": failed
        }));
    }
    assert_eq!(
        direct_limits_seen,
        vec![
            None,
            None,
            Some(2_671),
            Some(3_870),
            Some(5_670),
            Some(7_169),
            Some(7_919),
            Some(8_669)
        ],
        "D077 direct rate limits changed"
    );

    let (free_limit, _, free_device) = model::direct_limits(&rows, None);
    let free_device = free_device.expect("free occupancy is bounded");
    assert_eq!(free_limit, Some(8_669));
    let at_8669 = model::direct_eval(&rows, None, 8_669);
    let at_8670 = model::direct_eval(&rows, None, 8_670);
    assert!(at_8669.fits);
    assert!(!at_8670.fits);
    let margin_8669 = rows
        .iter()
        .map(|row| {
            let (elapsed, cpu) = model::direct_row_times(row, None, 8_669);
            let budget = u128::from(row.budget_ns);
            budget
                .saturating_sub(elapsed)
                .min(budget.saturating_mul(4).saturating_sub(cpu))
        })
        .min()
        .expect("nonempty rows");
    assert_eq!(margin_8669, 2_021);
    let binding_8670 = model::binding(&at_8670);
    assert_eq!(binding_8670["deficit_ns"].as_u64(), Some(27_293));
    assert_eq!(binding_8670["label"].as_str(), Some("steady:0:1000"));
    assert_eq!(binding_8670["caller"].as_str(), Some("scalar"));
    assert_eq!(binding_8670["loss"].as_str(), Some("late"));
    let free_device_busy = model::direct_eval(&rows, None, free_device).occupancy;
    let free_next_busy = model::direct_eval(&rows, None, free_device + 1).occupancy;
    assert!(free_device_busy <= u128::from(BUDGET_NS));
    assert!(free_next_busy > u128::from(BUDGET_NS));
    let free_edge = json!({
        "rate": null,
        "limit_ns": 8_669,
        "next_ns": 8_670,
        "fits_8669": true,
        "fits_8670": false,
        "margin_8669_ns": model::as_u64(margin_8669),
        "deficit_8670_ns": 27_293,
        "binding_8670": binding_8670,
        "device_limit_ns": free_device,
        "device_busy_ns_at_device_limit": model::as_u64(free_device_busy),
        "device_busy_ns_at_next": model::as_u64(free_next_busy)
    });

    let mut geometries = Vec::new();
    for &packets in PACKETS.iter() {
        let logical_bytes = packets
            .iter()
            .fold(0u128, |acc, &b| acc.saturating_add(u128::from(b)));
        let wire_bytes = packets.iter().fold(0u128, |acc, &b| {
            acc.saturating_add(u128::from(b) + u128::from(TAG))
        });
        let pass_bytes = packets.iter().fold(0u128, |acc, &b| {
            acc.saturating_add(2 * (u128::from(b) + u128::from(TAG)))
        });
        let fixed_elapsed = packets.iter().fold(0u128, |acc, &b| {
            acc.saturating_add(model::read_fixed_elapsed(b))
        });
        let fixed_cpu = packets.iter().fold(0u128, |acc, &b| {
            acc.saturating_add(model::read_fixed_cpu(b))
        });
        let hot_bytes = u128::from(HOT_BASE_BYTES) + u128::from(TAG) * (packets.len() as u128);
        let wire_fits = wire_bytes <= u128::from(WIRE_BYTES);
        let pass_fits = pass_bytes <= u128::from(H_VERIFY_PASS_BYTES);
        let elapsed_fits = fixed_elapsed <= u128::from(H_TRANSFER_ELAPSED);
        let cpu_fits = fixed_cpu <= u128::from(H_TRANSFER_CPU);
        let hot_fits = hot_bytes <= u128::from(HOT_LIMIT_BYTES);
        let within = wire_fits && pass_fits && elapsed_fits && cpu_fits && hot_fits;

        let mut cases = Vec::new();
        for rate in RATES {
            let inversion = model::invert(&rows, rate, packets);
            let at_zero = model::resident_eval(&rows, rate, packets, 0).fits;
            let at_16000 = model::resident_eval(&rows, rate, packets, RETAINED_STARTUP_NS).fits;
            assert_eq!(inversion.fits_at_zero, at_zero);
            assert_eq!(inversion.x_16000_fits, at_16000);
            if packets.is_empty() {
                if at_zero {
                    assert_eq!(inversion.status, "diagnostic_no_reads");
                    assert!(inversion.x_unbounded);
                    assert!(model::resident_eval(&rows, rate, packets, u64::MAX).fits);
                } else {
                    assert_eq!(inversion.status, "fail_at_zero");
                    assert!(!at_zero);
                    assert!(!at_16000);
                }
            } else if let Some(max_x) = inversion.x_max {
                assert_eq!(inversion.status, "fits");
                assert!(!inversion.x_unbounded);
                assert!(model::resident_eval(&rows, rate, packets, max_x).fits);
                assert!(!model::resident_eval(&rows, rate, packets, max_x + 1).fits);
                assert_eq!(inversion.checked_x, Some(max_x + 1));
                assert!(inversion.binding.is_some());
                if max_x > 0 {
                    assert!(model::resident_eval(&rows, rate, packets, max_x - 1).fits);
                }
                assert_eq!(inversion.x_16000_fits, max_x >= RETAINED_STARTUP_NS);
            } else {
                assert!(!at_zero);
                assert_eq!(inversion.status, "fail_at_zero");
                assert!(!at_16000);
                assert_eq!(inversion.checked_x, Some(0));
                assert!(inversion.binding.is_some());
            }
            // A hypothetical timing ceiling is not a joint fit if it borrows
            // someone else's transfer reservation, or performs no read.
            let eligible = within && !packets.is_empty() && rate.is_some();
            let screen_max = inversion.x_max.filter(|_| eligible);
            cases.push(json!({
                "rate": rate,
                "clock_fits_at_zero": inversion.fits_at_zero,
                "clock_status": inversion.status,
                "clock_x_max_ns": inversion.x_max,
                "screen_max_ns":screen_max,
                "x_unbounded": inversion.x_unbounded,
                "checked_x_ns": inversion.checked_x,
                "clock_x_16000_fits": inversion.x_16000_fits,
                "screen_at_16000":eligible && inversion.x_16000_fits,
                "binding": inversion.binding
            }));
        }
        geometries.push(json!({
            "packets": packets,
            "reads": packets.len(),
            "logical_bytes": model::as_u64(logical_bytes),
            "wire_bytes": model::as_u64(wire_bytes),
            "verify_pass_bytes": model::as_u64(pass_bytes),
            "fixed_read_elapsed_ns": model::as_u64(fixed_elapsed),
            "fixed_read_cpu_ns": model::as_u64(fixed_cpu),
            "hot_bytes": model::as_u64(hot_bytes),
            "hot_limit_bytes": HOT_LIMIT_BYTES,
            "receive_workspace_reused_bytes": RECEIVE_WORKSPACE_REUSED_BYTES,
            "original_transfer_reservation": {
                "wire_bytes": WIRE_BYTES,
                "verify_pass_bytes": H_VERIFY_PASS_BYTES,
                "elapsed_ns": H_TRANSFER_ELAPSED,
                "cpu_ns": H_TRANSFER_CPU,
                "hot_cap_bytes": HOT_LIMIT_BYTES,
                "wire_fits": wire_fits,
                "verify_pass_fits": pass_fits,
                "fixed_elapsed_fits": elapsed_fits,
                "fixed_cpu_fits": cpu_fits,
                "hot_fits": hot_fits
            },
            "within_original_transfer_reservation": within,
            "cases": cases
        }));
    }

    let contact_cap = WIRE_BYTES - TAG;
    assert_eq!(contact_cap, 30_720);
    let mut contact_cases = Vec::new();
    let mut best_contact: Option<u64> = None;
    for rate in RATES {
        let max_bytes = model::max_single_contact_at_x0(&rows, rate);
        if let Some(bytes) = max_bytes {
            assert!(bytes <= contact_cap);
            assert!(u128::from(bytes) + u128::from(TAG) <= u128::from(WIRE_BYTES));
            assert!(model::resident_eval(&rows, rate, &[bytes], 0).fits);
            if bytes < contact_cap {
                assert!(!model::resident_eval(&rows, rate, &[bytes + 1], 0).fits);
            }
            best_contact = Some(best_contact.map_or(bytes, |old| old.max(bytes)));
        } else {
            assert!(!model::resident_eval(&rows, rate, &[0], 0).fits);
        }
        contact_cases.push(json!({
            "rate": rate,
            "max_payload_bytes": max_bytes,
            "fits": max_bytes.is_some()
        }));
    }
    assert_eq!(best_contact, Some(22_736));
    let max_contact = json!({
        "x_ns": 0,
        "wire_limit_bytes": WIRE_BYTES,
        "control_bytes": TAG,
        "wire_payload_cap_bytes": contact_cap,
        "best_payload_bytes": best_contact,
        "by_rate": contact_cases
    });

    json!({
        "schema": "qoredb-goals/resident-budget/v1",
        "synthetic": true,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "protocol_sha256": protocol_pin,
        "controls_sha256": rows_pin,
        "cold_calendar": "unchanged_d070_not_repriced",
        "retained_startup_ns": RETAINED_STARTUP_NS,
        "removed_h_common_ns": {
            "elapsed": H_TRANSFER_ELAPSED,
            "cpu": H_TRANSFER_CPU
        },
        "hot_accounting": {
            "base_bytes": HOT_BASE_BYTES,
            "control_bytes_per_read": TAG,
            "receive_workspace_reused_bytes": RECEIVE_WORKSPACE_REUSED_BYTES,
            "limit_bytes": HOT_LIMIT_BYTES
        },
        "assumptions": [
            "x is unproven extra access ns per packet and is not free",
            "receive streams reuse the 30720 B H workspace",
            "screen requires finite bandwidth and reads within the transfer reservation",
            "max_single_contact_at_x0 is a wire and clock ceiling only",
            "D070 cold calendar is unchanged and not repriced"
        ],
        "d077": {
            "rates": direct_rates,
            "free_edge": free_edge
        },
        "resident": {
            "packet_geometries": geometries,
            "max_single_contact_at_x0": max_contact
        }
    })
}
