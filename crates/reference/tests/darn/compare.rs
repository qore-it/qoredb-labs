use serde_json::{Value, json};

pub(super) fn metric(value: &Value, path: &[&str]) -> u64 {
    let mut current = value;
    for key in path {
        current = current
            .get(*key)
            .unwrap_or_else(|| panic!("missing experimental traffic field {key}"));
    }
    current.as_u64().unwrap()
}

pub(super) fn assert_traffic(traffic: &Value, label: &str) {
    let index_total = metric(traffic, &["index", "total_bytes"]);
    let index_sum = metric(traffic, &["index", "read_bytes"])
        + metric(traffic, &["index", "probe_bytes"])
        + metric(traffic, &["index", "write_bytes"])
        + metric(traffic, &["index", "readback_bytes"]);
    assert_eq!(index_total, index_sum, "{label}: index traffic formula");
    let control_total = metric(traffic, &["control", "total_bytes"]);
    let control_sum = metric(traffic, &["control", "read_bytes"])
        + metric(traffic, &["control", "write_bytes"])
        + metric(traffic, &["control", "readback_bytes"]);
    assert_eq!(
        control_total, control_sum,
        "{label}: control traffic formula"
    );
    let payload_total = metric(traffic, &["payload", "total_bytes"]);
    let payload_sum = metric(traffic, &["payload", "read_bytes"])
        + metric(traffic, &["payload", "write_bytes"])
        + metric(traffic, &["payload", "readback_bytes"]);
    assert_eq!(
        payload_total, payload_sum,
        "{label}: payload traffic formula"
    );
    assert_eq!(
        metric(traffic, &["index_plus_control_bytes"]),
        index_total + control_total,
        "{label}: index plus control traffic"
    );
    assert_eq!(
        metric(traffic, &["total_traffic_bytes"]),
        index_total + control_total + payload_total,
        "{label}: total traffic"
    );
    let expected = metric(traffic, &["index", "readback_bytes"])
        + metric(traffic, &["control", "write_bytes"])
        + metric(traffic, &["payload", "write_bytes"]);
    assert_eq!(
        metric(traffic, &["proof", "actual_readback_bytes"]),
        expected,
        "{label}: proof readback reconciliation"
    );
    assert_eq!(
        traffic["proof"]["reconciled"],
        json!(true),
        "{label}: proof reconciled"
    );
    assert_eq!(
        metric(traffic, &["proof", "index_readback_minus_frame_bytes"]),
        0,
        "{label}: full frame proof"
    );
    assert_eq!(
        metric(traffic, &["proof", "actual_readback_bytes"]),
        metric(traffic, &["proof", "expected_readback_bytes"]),
        "{label}: proof expected bytes"
    );
    assert_eq!(
        metric(traffic, &["proof", "probe_reads"]),
        metric(traffic, &["commands", "index_probe_reads"]),
        "{label}: probe commands separate"
    );
    assert_eq!(
        metric(traffic, &["proof", "probe_bytes"]),
        metric(traffic, &["index", "probe_bytes"]),
        "{label}: probe bytes separate"
    );
}

pub(super) const MODELS: [(&str, u64, u64, u64, u64); 3] = [
    ("uniform", 1, 1, 1, 1),
    ("write_four", 1, 1, 4, 2),
    ("durable_four", 1, 1, 2, 4),
];

pub(super) fn weights() -> Value {
    json!({
        "order": ["read", "probe", "write", "readback"],
        "models": MODELS.iter().map(|(name, r, p, w, b)| json!({
            "name": name,
            "read": r,
            "probe": p,
            "write": w,
            "readback": b,
        })).collect::<Vec<_>>(),
        "charged_sizes": [512, 4096],
    })
}

fn number(value: &Value, key: &str) -> u64 {
    value
        .get(key)
        .unwrap_or_else(|| panic!("missing work tag {key}"))
        .as_u64()
        .unwrap()
}

fn cost(model: (u64, u64, u64, u64), categories: (u64, u64, u64, u64)) -> u64 {
    model.0 * categories.0
        + model.1 * categories.1
        + model.2 * categories.2
        + model.3 * categories.3
}

fn ppm(actual: u64, charged: u64) -> u64 {
    if actual == 0 {
        0
    } else {
        ((charged as u128 * 1_000_000) / actual as u128) as u64
    }
}

pub(super) fn ratio_ppm(base: u64, value: u64) -> u64 {
    if base == 0 {
        0
    } else {
        ((value as u128 * 1_000_000) / base as u128) as u64
    }
}

/// One strategy's measured work, including the pre-read charge separately.
pub(super) fn traffic(work: &Value) -> Value {
    let index_read = number(work, "index_read_bytes");
    let index_probe = number(work, "index_probe_bytes");
    let index_write = number(work, "index_write_bytes");
    let index_readback = number(work, "index_readback_bytes");
    let index_frame = number(work, "index_frame_bytes");
    let control_read = number(work, "control_read_bytes");
    let control_write = number(work, "control_write_bytes");
    let pack_read = number(work, "pack_read_bytes");
    let pack_write = number(work, "pack_write_bytes");
    let actual_readback = number(work, "readback_bytes");
    let control_readback = control_write;
    let payload_readback = pack_write;
    let expected_readback = index_readback + control_write + pack_write;

    let index_total = index_read + index_probe + index_write + index_readback;
    let control_total = control_read + control_write + control_readback;
    let payload_total = pack_read + pack_write + payload_readback;
    let index_plus_control = index_total + control_total;
    let total = index_total + control_total + payload_total;

    let reads = index_read + control_read + pack_read;
    let probe = index_probe;
    let writes = index_write + control_write + pack_write;
    let readback = index_readback + control_readback + payload_readback;
    let model_of = |name: &str| {
        let row = MODELS.iter().find(|row| row.0 == name).unwrap();
        (row.1, row.2, row.3, row.4)
    };

    let index_read_512 = number(work, "index_read_512");
    let index_probe_512 = number(work, "index_probe_512");
    let index_write_512 = number(work, "index_write_512");
    let index_readback_512 = number(work, "index_readback_512");
    let index_read_4096 = number(work, "index_read_4096");
    let index_probe_4096 = number(work, "index_probe_4096");
    let index_write_4096 = number(work, "index_write_4096");
    let index_readback_4096 = number(work, "index_readback_4096");

    let reads_512 = index_read_512 + control_read + pack_read;
    let probe_512 = index_probe_512;
    let writes_512 = index_write_512 + control_write + pack_write;
    let readback_512 = index_readback_512 + control_readback + payload_readback;
    let reads_4096 = index_read_4096 + control_read + pack_read;
    let probe_4096 = index_probe_4096;
    let writes_4096 = index_write_4096 + control_write + pack_write;
    let readback_4096 = index_readback_4096 + control_readback + payload_readback;

    let index_512_total = index_read_512 + index_probe_512 + index_write_512 + index_readback_512;
    let index_4096_total =
        index_read_4096 + index_probe_4096 + index_write_4096 + index_readback_4096;

    let mut weighted = serde_json::Map::new();
    for (name, _, _, _, _) in MODELS {
        let model = model_of(name);
        weighted.insert(
            name.to_owned(),
            json!({
                "exact": cost(model, (reads, probe, writes, readback)),
                "charged_512": cost(model, (reads_512, probe_512, writes_512, readback_512)),
                "charged_4096": cost(model, (reads_4096, probe_4096, writes_4096, readback_4096)),
                "index_charged_512": cost(
                    model,
                    (index_read_512, index_probe_512, index_write_512, index_readback_512)
                ),
                "index_charged_4096": cost(
                    model,
                    (index_read_4096, index_probe_4096, index_write_4096, index_readback_4096)
                ),
            }),
        );
    }

    json!({
        "index": {
            "read_bytes": index_read,
            "probe_bytes": index_probe,
            "write_bytes": index_write,
            "readback_bytes": index_readback,
            "frame_bytes": index_frame,
            "total_bytes": index_total,
        },
        "control": {
            "read_bytes": control_read,
            "write_bytes": control_write,
            "readback_bytes": control_readback,
            "total_bytes": control_total,
        },
        "payload": {
            "read_bytes": pack_read,
            "write_bytes": pack_write,
            "readback_bytes": payload_readback,
            "total_bytes": payload_total,
        },
        "proof": {
            "actual_readback_bytes": actual_readback,
            "expected_readback_bytes": expected_readback,
            "reconciled": actual_readback == expected_readback && index_readback == index_frame,
            "index_readback_minus_frame_bytes": index_readback - index_frame,
            "probe_reads": number(work, "index_probe_reads"),
            "probe_bytes": index_probe,
            "probe_512": index_probe_512,
            "probe_4096": index_probe_4096,
        },
        "index_plus_control_bytes": index_plus_control,
        "total_traffic_bytes": total,
        "sector_traffic": {
            "exact_index_bytes": index_total,
            "index_512_bytes": index_512_total,
            "index_4096_bytes": index_4096_total,
            "full_512_bytes": reads_512 + probe_512 + writes_512 + readback_512,
            "full_4096_bytes": reads_4096 + probe_4096 + writes_4096 + readback_4096,
        },
        "commands": {
            "index_reads": number(work, "index_reads"),
            "index_probe_reads": number(work, "index_probe_reads"),
            "index_writes": number(work, "index_writes"),
            "index_ranges": number(work, "index_ranges"),
            "index_partial_pages": number(work, "index_partial_pages"),
            "index_repair_pages": number(work, "index_repair_pages"),
            "index_repair_syncs": number(work, "index_repair_syncs"),
            "index_syncs": number(work, "index_syncs"),
            "index_dir_syncs": number(work, "index_dir_syncs"),
            "control_syncs": number(work, "control_syncs"),
            "pack_reads": number(work, "pack_reads"),
            "pack_writes": number(work, "pack_writes"),
            "pack_syncs": number(work, "pack_syncs"),
            "directory_syncs": number(work, "directory_syncs"),
            "switches": number(work, "switches"),
        },
        "weighted": weighted,
        "sensitivity": {
            "index_write_512_minus_exact": index_write_512 - index_write,
            "index_write_4096_minus_exact": index_write_4096 - index_write,
            "index_write_512_over_exact_ppm": ppm(index_write, index_write_512),
            "index_write_4096_over_exact_ppm": ppm(index_write, index_write_4096),
            "index_read_512_over_exact_ppm": ppm(index_read, index_read_512),
            "index_read_4096_over_exact_ppm": ppm(index_read, index_read_4096),
            "index_readback_512_over_exact_ppm": ppm(index_readback, index_readback_512),
            "index_readback_4096_over_exact_ppm": ppm(index_readback, index_readback_4096),
            "index_probe_512_over_exact_ppm": ppm(index_probe, index_probe_512),
            "index_probe_4096_over_exact_ppm": ppm(index_probe, index_probe_4096),
            "index_total_512_over_exact_ppm": ppm(index_total, index_512_total),
            "index_total_4096_over_exact_ppm": ppm(index_total, index_4096_total),
            "full_total_512_over_exact_ppm": ppm(
                total,
                reads_512 + probe_512 + writes_512 + readback_512
            ),
            "full_total_4096_over_exact_ppm": ppm(
                total,
                reads_4096 + probe_4096 + writes_4096 + readback_4096
            ),
        },
    })
}

/// Compare a strategy against a baseline for each scalar traffic metric.
pub(super) fn ratios(baseline: &Value, candidate: &Value) -> Value {
    let scalar = |value: &Value, keys: &[&str]| -> u64 {
        keys.iter()
            .fold(value, |current, key| current.get(*key).unwrap())
            .as_u64()
            .unwrap()
    };
    let metrics = [
        ("index_write_bytes", vec!["index", "write_bytes"]),
        ("index_read_bytes", vec!["index", "read_bytes"]),
        ("index_probe_bytes", vec!["index", "probe_bytes"]),
        ("index_readback_bytes", vec!["index", "readback_bytes"]),
        ("index_total_bytes", vec!["index", "total_bytes"]),
        ("index_plus_control_bytes", vec!["index_plus_control_bytes"]),
        ("total_traffic_bytes", vec!["total_traffic_bytes"]),
        ("full_512_bytes", vec!["sector_traffic", "full_512_bytes"]),
        ("full_4096_bytes", vec!["sector_traffic", "full_4096_bytes"]),
    ];
    let mut out = serde_json::Map::new();
    for (name, path) in metrics {
        let path: Vec<&str> = path;
        let base = scalar(baseline, &path);
        let value = scalar(candidate, &path);
        out.insert(
            name.to_owned(),
            json!({
                "baseline": base,
                "value": value,
                "delta": value as i128 - base as i128,
                "ratio_ppm": ratio_ppm(base, value),
            }),
        );
    }
    let mut weights_out = serde_json::Map::new();
    for (name, _, _, _, _) in MODELS {
        let base = baseline["weighted"][name]["exact"].as_u64().unwrap();
        let value = candidate["weighted"][name]["exact"].as_u64().unwrap();
        let base_512 = baseline["weighted"][name]["charged_512"].as_u64().unwrap();
        let value_512 = candidate["weighted"][name]["charged_512"].as_u64().unwrap();
        let base_4096 = baseline["weighted"][name]["charged_4096"].as_u64().unwrap();
        let value_4096 = candidate["weighted"][name]["charged_4096"]
            .as_u64()
            .unwrap();
        weights_out.insert(
            name.to_owned(),
            json!({
                "exact": {"baseline": base, "value": value, "ratio_ppm": ratio_ppm(base, value)},
                "charged_512": {"baseline": base_512, "value": value_512, "ratio_ppm": ratio_ppm(base_512, value_512)},
                "charged_4096": {"baseline": base_4096, "value": value_4096, "ratio_ppm": ratio_ppm(base_4096, value_4096)},
            }),
        );
    }
    json!({"metrics": out, "weighted": weights_out})
}
