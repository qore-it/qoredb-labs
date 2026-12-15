//! Shared assertions for the offline `qoredb repair-code` report.

use serde_json::Value;

use crate::support::SLOTS;

pub const MEMBER_FIELDS: &[&str] = &[
    "checked",
    "missing",
    "damaged",
    "created",
    "repaired",
    "read_bytes",
    "written_bytes",
    "readback_bytes",
];

pub const REPORT_FIELDS: &[&str] = &[
    "store_id",
    "head",
    "external_through",
    "external_ranges",
    "external_bytes",
    "after",
    "through",
    "next",
    "group",
    "withhold",
    "scanned_ranges",
    "shard_bytes",
    "source_read_bytes",
    "pair_checks",
    "pair_rejections",
    "members",
];

pub fn member(report: &Value, index: usize) -> &Value {
    &report["members"]
        .as_array()
        .unwrap_or_else(|| panic!("report has no member array: {report}"))[index]
}

pub fn member_sum(report: &Value, field: &str) -> u64 {
    (0..SLOTS)
        .map(|index| member(report, index)[field].as_u64().unwrap_or(0))
        .sum()
}

pub fn assert_report(report: &Value) {
    for field in REPORT_FIELDS {
        assert!(
            report.get(*field).is_some(),
            "repair report misses {field}: {report}"
        );
    }
    assert!(report["store_id"].is_array(), "{report}");
    for field in [
        "head",
        "external_through",
        "external_ranges",
        "external_bytes",
        "after",
        "through",
        "scanned_ranges",
        "shard_bytes",
        "source_read_bytes",
        "pair_checks",
        "pair_rejections",
    ] {
        assert!(
            report[field].as_u64().is_some(),
            "{field} is not a count: {report}"
        );
    }
    assert!(
        report["next"].is_null() || report["next"].as_u64().is_some(),
        "{report}"
    );
    for field in ["group", "withhold"] {
        assert!(
            report[field].is_null() || report[field].as_u64().is_some_and(|pair| pair < 4),
            "{field} is not a pair: {report}"
        );
    }
    let members = report["members"]
        .as_array()
        .unwrap_or_else(|| panic!("members is not an array: {report}"));
    assert_eq!(members.len(), SLOTS, "one entry per slot: {report}");
    for (index, entry) in members.iter().enumerate() {
        for field in MEMBER_FIELDS {
            assert!(
                entry[field].as_u64().is_some(),
                "member {index} misses {field}: {report}"
            );
        }
    }
}
