use crate::support::{inventory_bytes, offer_line, rows, verify_cli, write_trace};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::fs;
use std::process::Output;

fn assert_invalid(output: &Output) -> String {
    assert_eq!(
        output.status.code(),
        Some(1),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "invalid input printed a report: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    let error = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(!error.is_empty());
    error
}

fn reject(output: &Output, needle: &str) {
    let error = assert_invalid(output);
    assert!(
        error.contains(needle),
        "expected {needle:?} in error: {error:?}"
    );
}

fn different_pin(pin: &str) -> String {
    let mut bytes = pin.as_bytes().to_vec();
    bytes[63] = if bytes[63] == b'0' { b'1' } else { b'0' };
    String::from_utf8(bytes).unwrap()
}

fn inventory_variant(inventory: &[u8], edit: impl FnOnce(&mut Value)) -> (Vec<u8>, String) {
    let mut value: Value = serde_json::from_slice(inventory).unwrap();
    edit(&mut value);
    let bytes = serde_json::to_vec(&value).unwrap();
    let pin = sha256_hex(&bytes);
    (bytes, pin)
}

fn edited(line: &[u8], edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut value: Value = serde_json::from_slice(line).unwrap();
    edit(&mut value);
    let mut bytes = serde_json::to_vec(&value).unwrap();
    bytes.push(b'\n');
    bytes
}

#[test]
fn linked_input_files_are_not_an_independent_trace() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let bytes = inventory_bytes();
    let pin = sha256_hex(&bytes);
    let inventory = p.join("inventory");
    fs::write(&inventory, &bytes).unwrap();
    let trace = p.join("trace");
    let digest = write_trace(&trace, &offer_line(&pin, 0, &rows()[0], 0, None));
    let link = p.join("link");
    std::os::unix::fs::symlink(&trace, &link).unwrap();
    let error = assert_invalid(&verify_cli(&inventory, &pin, &link, &digest));
    assert!(!error.contains("missing, truncated"), "opened the symlink");
    fs::hard_link(&trace, p.join("alias")).unwrap();
    reject(
        &verify_cli(&inventory, &pin, &trace, &digest),
        "invalid interval input type",
    );
}

#[test]
fn wrong_pins_source_and_inventory_setup_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let inventory = inventory_bytes();
    let pin = sha256_hex(&inventory);
    let inventory_path = dir.path().join("inventory.json");
    let trace_path = dir.path().join("trace.jsonl");
    fs::write(&inventory_path, &inventory).unwrap();
    let windows = rows();
    let first = offer_line(&pin, 0, &windows[0], 0, None);
    let trace_pin = write_trace(&trace_path, &first);

    reject(
        &verify_cli(
            &inventory_path,
            &different_pin(&pin),
            &trace_path,
            &trace_pin,
        ),
        "invalid inventory size or pin",
    );
    reject(
        &verify_cli(&inventory_path, &"0".repeat(64), &trace_path, &trace_pin),
        "invalid inventory size or pin",
    );
    reject(
        &verify_cli(&inventory_path, &pin[..63], &trace_path, &trace_pin),
        "invalid inventory size or pin",
    );
    reject(
        &verify_cli(&inventory_path, &pin, &trace_path, &"0".repeat(64)),
        "invalid trace pin",
    );
    reject(
        &verify_cli(&inventory_path, &pin, &trace_path, "short"),
        "invalid trace pin",
    );

    let check = |edit: &dyn Fn(&mut Value), needle: &str| {
        let (bytes, bad_pin) = inventory_variant(&inventory, |value| edit(value));
        fs::write(&inventory_path, bytes).unwrap();
        let output = verify_cli(&inventory_path, &bad_pin, &trace_path, &trace_pin);
        reject(&output, needle);
        fs::write(&inventory_path, &inventory).unwrap();
    };

    check(
        &|value| value["schema"] = json!("qoredb-goals/interval-inventory/v2"),
        "unexpected D078 controls",
    );
    check(
        &|value| value["controls_sha256"] = json!(sha256_hex(b"other controls")),
        "unexpected D078 controls",
    );
    check(
        &|value| value["queue_depth"] = json!(4097),
        "unexpected D078 controls",
    );
    check(
        &|value| value["shared_intervals"][0] = json!([16_385, 0, 0]),
        "unexpected D078 controls",
    );
    check(
        &|value| value["runner"] = json!("not-a-hash"),
        "invalid setup reference",
    );
    check(
        &|value| value["authorization"] = json!("0".repeat(64)),
        "invalid setup reference",
    );
    check(
        &|value| value["devices"][1]["hardware"] = json!("0".repeat(64)),
        "invalid device reference",
    );
    check(
        &|value| value["devices"][2]["controller"] = json!("A".repeat(64)),
        "invalid device reference",
    );
    check(
        &|value| {
            let first = value["devices"][0]["id"].clone();
            value["devices"][2]["id"] = first;
        },
        "aliased device, power or controller domain",
    );
    check(
        &|value| {
            value.as_object_mut().unwrap().remove("authorization");
        },
        "missing field",
    );
    check(&|value| value["extra"] = json!(true), "unknown field");

    let (recorded, recorded_pin) =
        inventory_variant(&inventory, |value| value["source"] = json!("recorded"));
    fs::write(&inventory_path, recorded).unwrap();
    let line = offer_line(&recorded_pin, 0, &windows[0], 0, None);
    let line_pin = write_trace(&trace_path, &line);
    let output = verify_cli(&inventory_path, &recorded_pin, &trace_path, &line_pin);
    assert_invalid(&output);

    fs::write(&inventory_path, &inventory).unwrap();
    let recorded_line = edited(&first, |value| value["source"] = json!("recorded"));
    let recorded_line_pin = write_trace(&trace_path, &recorded_line);
    reject(
        &verify_cli(&inventory_path, &pin, &trace_path, &recorded_line_pin),
        "offer schedule or setup differs",
    );
}

#[test]
fn trace_schedule_duty_reply_and_truncation_damage_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let inventory = inventory_bytes();
    let pin = sha256_hex(&inventory);
    let inventory_path = dir.path().join("inventory.json");
    let trace_path = dir.path().join("trace.jsonl");
    fs::write(&inventory_path, &inventory).unwrap();
    let windows = rows();
    let first = offer_line(&pin, 0, &windows[0], 0, None);
    let check = |bytes: &[u8], needle: &str| {
        let trace_pin = write_trace(&trace_path, bytes);
        reject(
            &verify_cli(&inventory_path, &pin, &trace_path, &trace_pin),
            needle,
        );
    };

    check(b"", "invalid interval input type");
    let mut header = b"header\n".to_vec();
    header.extend_from_slice(&first);
    check(&header, "missing, truncated");
    check(&first[..first.len() - 1], "missing, truncated");
    check(b"{not json}\n", "invalid trace record 1");
    let dup_field = String::from_utf8(first.clone())
        .unwrap()
        .replacen("{", "{\"row\":0,", 1);
    check(dup_field.as_bytes(), "invalid trace record 1");
    check(&first, "missing, truncated");

    let remove_terminal = edited(&first, |value| {
        value.as_object_mut().unwrap().remove("terminal");
    });
    check(&remove_terminal, "invalid trace record 1");
    let extra_field = edited(&first, |value| value["extra"] = json!(true));
    check(&extra_field, "invalid trace record 1");
    let mut duplicate = first.clone();
    duplicate.extend_from_slice(&first);
    check(&duplicate, "offer schedule or setup differs");
    check(
        &edited(&first, |value| value["seq"] = json!(1)),
        "offer schedule or setup differs",
    );
    check(
        &edited(&first, |value| value["offered_ns"] = json!(1)),
        "offer schedule or setup differs",
    );
    check(
        &edited(&first, |value| value["pending"] = json!(true)),
        "offer schedule or setup differs",
    );
    check(
        &edited(&first, |value| {
            value["inventory_sha256"] = json!(sha256_hex(b"wrong inventory"));
        }),
        "offer schedule or setup differs",
    );
    check(
        &edited(&first, |value| value["source"] = json!("recorded")),
        "offer schedule or setup differs",
    );

    check(
        &edited(&first, |value| value["predecessor"][0] = json!(30_719)),
        "unexpected duty size",
    );
    check(
        &edited(&first, |value| value["terminal"][0] = json!(2_047)),
        "unexpected duty size",
    );
    check(
        &edited(&first, |value| value["votes"][0][0] = json!(24_576)),
        "unexpected duty size",
    );
    let mut lines: Vec<Vec<u8>> = (0..5)
        .map(|row| offer_line(&pin, row, &windows[row], 0, None))
        .collect();
    lines[4] = edited(&lines[4], |value| value["votes"][0][0] = json!(28_672));
    check(&lines.concat(), "unexpected duty size");

    check(
        &edited(&first, |value| value["votes"][0] = Value::Null),
        "missing submitted vote",
    );
    check(
        &edited(&first, |value| value["replies"] = json!(4)),
        "missing acknowledgement",
    );
    check(
        &edited(&first, |value| value["replies"] = json!(7)),
        "unavailable responder credited",
    );
    check(
        &edited(&first, |value| value["terminal"] = Value::Null),
        "missing acknowledgement",
    );
    check(
        &edited(&first, |value| value["cpu_ns"] = json!(0)),
        "missing acknowledgement",
    );
    check(
        &edited(&first, |value| {
            let other = value["votes"][2].clone();
            value["votes"][1] = other;
        }),
        "unexpected vote delivery",
    );
    check(
        &edited(&first, |value| value["choice_ns"] = json!(0)),
        "choice without a completed predecessor",
    );
    check(
        &edited(&first, |value| value["choice_ns"] = Value::Null),
        "vote before choice",
    );
    check(
        &edited(&first, |value| value["until_ns"] = json!(0)),
        "invalid offer or CPU clock",
    );
}
