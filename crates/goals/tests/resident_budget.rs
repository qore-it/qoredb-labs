//! Deterministic inverse-cost falsifier for resident indexed history. Synthetic only.
#[path = "resident_budget/model.rs"]
mod model;
#[path = "resident_budget/report.rs"]
mod report;

const ROWS_BYTES: &[u8] = include_bytes!("../../../docs/research/intervals-078-rows.json");
const PROTOCOL_BYTES: &[u8] = include_bytes!("../../../docs/research/resident-protocol.md");

#[test]
fn resident_budget_inverse_cost_falsifier() {
    let value = report::run(ROWS_BYTES, PROTOCOL_BYTES);
    let line = serde_json::to_string(&value).expect("compact resident report");
    println!("\nQOREDB_RESIDENT_BUDGET {line}");
}

#[test]
fn only_documented_predecessor_costs_can_leave_the_path() {
    use model::*;
    let pass = H_VERIFY_PASS_BYTES.div_ceil(32);
    assert_eq!(
        H_TRANSFER_ELAPSED,
        1_500 + (8 * WIRE_BYTES).div_ceil(WIRE_GBPS) + pass
    );
    assert_eq!(H_TRANSFER_CPU, 2_000 + pass);
    assert_eq!(byte_time(4097, Some(16)), 257);
    assert_eq!(read_fixed_elapsed(4096), 1500 + 369 + 288);
    assert_eq!(read_fixed_cpu(4096), 2000 + 288);
    let mut altered = ROWS_BYTES.to_vec();
    altered.push(b'\n');
    assert!(parse_rows(&altered, ROWS_PIN).is_err());
}

#[test]
fn contact_geometry_at_the_measured_maximum() {
    use model::*;
    use serde_json::json;
    const CHALLENGE: &[u8] = include_bytes!("../../../docs/research/resident-contact-protocol.md");
    let raw = include_bytes!("fixtures/resident-files.json")
        .strip_suffix(b"\n")
        .unwrap();
    let pin = qoredb_goals::canonical::sha256_hex(raw);
    assert_eq!(
        pin,
        "a6e566f1812282865567f5ae02b2f719973f3d9641e30e196d542182b46adae0"
    );
    let evidence: serde_json::Value = serde_json::from_slice(raw).unwrap();
    assert_eq!(evidence["protocol_sha256"], PROTOCOL_PIN);
    let page = evidence["hot_directory_bytes"].as_u64().unwrap();
    let point = evidence["work"]["max_body"].as_u64().unwrap();
    let span = evidence["work"]["max_offset_span"].as_u64().unwrap();
    let rows = parse_rows(ROWS_BYTES, ROWS_PIN).unwrap();
    let mut cells = Vec::new();
    for (name, packets, scatter) in [
        ("caller", &[page, point][..], false),
        ("contiguous", &[page + span][..], false),
        ("at_bank", &[page + point][..], true),
        ("oracle", &[page + point][..], true),
        ("all_inputs", &[page, span][..], false),
    ] {
        let wire = packets.iter().sum::<u64>() + packets.len() as u64 * TAG;
        let within = wire <= WIRE_BYTES
            && 2 * wire <= H_VERIFY_PASS_BYTES
            && HOT_BASE_BYTES + TAG * packets.len() as u64 <= HOT_LIMIT_BYTES
            && packets.iter().map(|&b| read_fixed_elapsed(b)).sum::<u128>()
                <= u128::from(H_TRANSFER_ELAPSED)
            && packets.iter().map(|&b| read_fixed_cpu(b)).sum::<u128>()
                <= u128::from(H_TRANSFER_CPU);
        for rate in RATES {
            // Two local byte transfers even when the caller makes one request.
            let rounding = if scatter {
                as_u64(
                    byte_time(page, rate) + byte_time(point, rate) - byte_time(page + point, rate),
                )
            } else {
                0
            };
            let result = invert(&rows, rate, packets);
            let bound = result.x_max.and_then(|x| x.checked_sub(rounding));
            let fail = bound.map_or(0, |x| x + 1);
            let next = resident_eval(&rows, rate, packets, fail + rounding);
            assert!(!next.fits);
            if let Some(x) = bound {
                assert!(resident_eval(&rows, rate, packets, x + rounding).fits);
            }
            cells.push(json!({"name":name,"rate":rate,"wire_bytes":wire,
                "clock_limit_ns":bound,"within_reservation":within,
                "screen_max_ns":bound.filter(|_|within && rate.is_some()),
                "next_ns":fail,"binding":binding(&next)}));
        }
    }
    println!(
        "\nQOREDB_RESIDENT_CONTACT_BUDGET {}",
        json!({
            "protocol_sha256":qoredb_goals::canonical::sha256_hex(CHALLENGE),
            "input_sha256":pin,
            "synthetic":true,"qualification_evidence":false,"promotion":false,
            "deployment_authorized":false,"cells":cells
        })
    );
}
