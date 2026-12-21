use super::model::{Clock, Entry, Queue, Surface, Traffic};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

type ClockKey = (u64, Option<u64>, u64);

fn require_keys(value: &Value, required: &[&str], what: &str) {
    let keys = value
        .as_object()
        .unwrap_or_else(|| panic!("{what} must be an object"))
        .keys()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    for key in required {
        assert!(keys.contains(key), "{what} lacks required key {key}");
    }
}

fn u64_field(value: &Value, key: &str, what: &str) -> u64 {
    value[key].as_u64().unwrap_or_else(|| {
        panic!(
            "{what}.{key} must be an unsigned integer, got {}",
            value[key]
        )
    })
}

fn optional_u64(value: &Value, key: &str, what: &str) -> Option<u64> {
    match value.get(key) {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_u64()
                .unwrap_or_else(|| panic!("{what}.{key} must be null or unsigned, got {v}")),
        ),
    }
}

fn traffic(value: &Value, expected: &Traffic, name: &str) {
    require_keys(
        value,
        &["pool", "source", "target", "wire", "space", "memory"],
        &format!("{name}.traffic"),
    );
    for (key, want) in [
        ("pool", expected.pool),
        ("source", expected.source),
        ("target", expected.target),
        ("wire", expected.wire),
        ("space", expected.space),
        ("memory", expected.memory),
    ] {
        assert_eq!(
            u64_field(value, key, &format!("{name}.traffic")),
            want,
            "{name}.traffic.{key}"
        );
    }
}

fn queue(value: &Value, expected: Option<&Queue>, name: &str) {
    let Some(expected) = expected else {
        assert!(value.is_null(), "{name}.queue should be null, got {value}");
        return;
    };
    require_keys(
        value,
        &["slots", "bytes", "audit_bps", "repair_bps", "drain"],
        &format!("{name}.queue"),
    );
    for (key, want) in [
        ("slots", expected.slots),
        ("bytes", expected.bytes),
        ("audit_bps", expected.audit_bps),
        ("repair_bps", expected.repair_bps),
        ("drain", expected.drain),
    ] {
        assert_eq!(
            u64_field(value, key, &format!("{name}.queue")),
            want,
            "{name}.queue.{key}"
        );
    }
}

pub(super) fn parse_clocks(value: &Value, name: &str) -> BTreeMap<ClockKey, Clock> {
    let array = value
        .as_array()
        .unwrap_or_else(|| panic!("{name}.clocks must be an array"));
    let mut clocks = BTreeMap::new();
    for (index, item) in array.iter().enumerate() {
        let what = format!("{name}.clocks[{index}]");
        require_keys(item, &["seal", "rate", "link_gbps", "at_16000"], &what);
        let seal = u64_field(item, "seal", &what);
        let rate = optional_u64(item, "rate", &what);
        let link_gbps = u64_field(item, "link_gbps", &what);
        let at_16000 = item["at_16000"]
            .as_bool()
            .unwrap_or_else(|| panic!("{what}.at_16000 must be boolean"));
        let clock = Clock {
            seal,
            rate,
            link_gbps,
            limit_ns: optional_u64(item, "limit_ns", &what),
            foreground_ns: optional_u64(item, "foreground_ns", &what),
            device_ns: optional_u64(item, "device_ns", &what),
            reply_ns: optional_u64(item, "reply_ns", &what),
            guarded_ns: optional_u64(item, "guarded_ns", &what),
            at_16000,
        };
        let key = (seal, rate, link_gbps);
        assert!(
            clocks.insert(key, clock).is_none(),
            "{what} duplicates profile {key:?}"
        );
    }
    clocks
}

fn expected_clocks(entry: &Entry) -> BTreeMap<ClockKey, Clock> {
    entry
        .clocks
        .iter()
        .map(|c| ((c.seal, c.rate, c.link_gbps), c.clone()))
        .collect()
}

pub(super) fn assert_matches(actual: &Value, surface: &Surface) {
    let entries = actual.as_array().expect("protection prices array");
    assert_eq!(entries.len(), surface.entries.len(), "architecture count");
    for (index, (got, expected)) in entries.iter().zip(&surface.entries).enumerate() {
        let what = format!("architecture[{index}]");
        require_keys(got, &["name", "traffic", "queue", "clocks"], &what);
        assert_eq!(got["name"].as_str(), Some(expected.name), "{what}.name");
        traffic(&got["traffic"], &expected.traffic, expected.name);
        queue(&got["queue"], expected.queue.as_ref(), expected.name);
        let got_clocks = parse_clocks(&got["clocks"], expected.name);
        let want_clocks = expected_clocks(expected);
        assert_eq!(
            got_clocks.len(),
            want_clocks.len(),
            "{} clock count",
            expected.name
        );
        assert_eq!(
            got_clocks, want_clocks,
            "{} protection clocks",
            expected.name
        );
    }
}
