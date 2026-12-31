pub(super) use super::weft_support::work_value as counts;
use super::weft_support::{self, normalized};
use qoredb_reference::next::{BankWrite, Engine, IndexLayout, Layout, Work};
use serde_json::{Map, Value, json};
use std::path::Path;

#[derive(Clone, Copy)]
pub(super) struct Strategy {
    pub name: &'static str,
    pub layout: IndexLayout,
    pub method: BankWrite,
}

pub(super) const STRATEGIES: [Strategy; 5] = [
    Strategy {
        name: "paired_whole",
        layout: IndexLayout::Paired,
        method: BankWrite::Whole,
    },
    Strategy {
        name: "paired_compare",
        layout: IndexLayout::Paired,
        method: BankWrite::Compare,
    },
    Strategy {
        name: "darn_whole",
        layout: IndexLayout::Darn,
        method: BankWrite::Whole,
    },
    Strategy {
        name: "darn_darn",
        layout: IndexLayout::Darn,
        method: BankWrite::Darn,
    },
    Strategy {
        name: "darn_compare",
        layout: IndexLayout::Darn,
        method: BankWrite::Compare,
    },
];

pub(super) fn layout_name(layout: IndexLayout) -> &'static str {
    match layout {
        IndexLayout::Loose => "Loose",
        IndexLayout::Compact => "Compact",
        IndexLayout::Paired => "Paired",
        IndexLayout::Darn => "Darn",
    }
}

pub(super) fn method_name(method: BankWrite) -> &'static str {
    match method {
        BankWrite::Whole => "Whole",
        BankWrite::Compare => "Compare",
        BankWrite::Darn => "Darn",
    }
}

pub(super) fn default_method(layout: IndexLayout) -> BankWrite {
    if layout == IndexLayout::Darn {
        BankWrite::Darn
    } else {
        BankWrite::Whole
    }
}

pub(super) fn create(root: &Path, strategy: Strategy) -> Engine {
    let mut db = Engine::create_with_index(Layout::local(root), strategy.layout).unwrap();
    assert_eq!(db.index_layout(), strategy.layout);
    assert_eq!(db.bank_write(), default_method(strategy.layout));
    db.set_bank_write(strategy.method).unwrap();
    assert_eq!(db.bank_write(), strategy.method);
    db
}

pub(super) fn open(root: &Path, strategy: Strategy) -> Engine {
    let mut db = Engine::open(root).unwrap();
    assert_eq!(db.index_layout(), strategy.layout);
    assert_eq!(db.bank_write(), default_method(strategy.layout));
    db.set_bank_write(strategy.method).unwrap();
    assert_eq!(db.bank_write(), strategy.method);
    db
}

pub(super) fn diff(before: Work, after: Work, key: &str) -> u64 {
    let old = counts(before);
    let new = counts(after);
    let old = old
        .get(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .as_u64()
        .unwrap();
    let new = new
        .get(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .as_u64()
        .unwrap();
    new.checked_sub(old)
        .unwrap_or_else(|| panic!("counter {key} decreased"))
}

pub(super) fn delta(before: Work, after: Work) -> Value {
    let old = counts(before);
    let new = counts(after);
    let mut out = Map::new();
    for (key, old) in old.as_object().unwrap() {
        if key == "index_predecessor_peak" {
            continue;
        }
        let old = old.as_u64().unwrap();
        let new = new.get(key).unwrap().as_u64().unwrap();
        out.insert(key.clone(), json!(new.checked_sub(old).unwrap()));
    }
    Value::Object(out)
}

const LOGICAL_KEYS: [&str; 13] = [
    "index_reads",
    "index_writes",
    "index_retired",
    "index_syncs",
    "index_dir_syncs",
    "control_syncs",
    "directory_syncs",
    "pack_reads",
    "pack_writes",
    "pack_syncs",
    "switches",
    "recovered_switches",
    "rolled_back_switches",
];

fn pick_keys(value: &Value, keys: &[&str]) -> Value {
    let source = value.as_object().unwrap();
    let mut out = Map::new();
    for key in keys {
        out.insert((*key).to_owned(), source.get(*key).unwrap().clone());
    }
    Value::Object(out)
}

pub(super) fn logical_work(w: Work) -> Value {
    let mut fields = weft_support::counts(w);
    fields["recovered_switches"] = json!(w.recovered_switches);
    fields["rolled_back_switches"] = json!(w.rolled_back_switches);
    pick_keys(&fields, &LOGICAL_KEYS)
}

pub(super) fn logical_delta(before: Work, after: Work) -> Value {
    pick_keys(&delta(before, after), &LOGICAL_KEYS)
}

fn assert_charge(key: &str, actual: u64, c512: u64, c4096: u64) {
    assert!(c512 >= actual, "{key}: 512 charge {c512} < actual {actual}");
    assert!(
        c4096 >= actual,
        "{key}: 4096 charge {c4096} < actual {actual}"
    );
    assert!(
        c4096 >= c512,
        "{key}: 4096 charge {c4096} < 512 charge {c512}"
    );
    assert_eq!(c512 % 512, 0, "{key}: 512 charge not sector multiple");
    assert_eq!(c4096 % 4096, 0, "{key}: 4096 charge not page multiple");
}

/// Healthy runs: full proof readback, no repairs, charged ranges separate.
pub(super) fn assert_work(w: Work) {
    let value = counts(w);
    assert_eq!(value.as_object().unwrap().len(), 44);
    assert_eq!(
        w.readback_bytes,
        w.index_readback_bytes + w.control_write_bytes + w.pack_write_bytes,
        "proof readback must reconcile"
    );
    assert_eq!(
        w.index_readback_bytes, w.index_frame_bytes,
        "proof must read every complete candidate frame"
    );
    assert_eq!(
        (
            w.index_repair_pages,
            w.index_repair_bytes,
            w.index_repair_syncs
        ),
        (0, 0, 0),
        "unexpected index repair"
    );
    assert!(w.index_write_bytes <= w.index_frame_bytes);
    assert!(w.index_partial_pages <= w.index_writes);
    assert!(w.index_ranges >= w.index_partial_pages);
    assert!(
        w.index_ranges >= w.index_writes,
        "every candidate page needs a positioned write"
    );
    assert_charge(
        "index_write",
        w.index_write_bytes,
        w.index_write_512,
        w.index_write_4096,
    );
    assert_charge(
        "index_read",
        w.index_read_bytes,
        w.index_read_512,
        w.index_read_4096,
    );
    assert_charge(
        "index_readback",
        w.index_readback_bytes,
        w.index_readback_512,
        w.index_readback_4096,
    );
    assert_charge(
        "index_probe",
        w.index_probe_bytes,
        w.index_probe_512,
        w.index_probe_4096,
    );
    assert_eq!(
        w.index_probe_reads > 0,
        w.index_probe_bytes > 0,
        "probe reads and bytes must agree"
    );
}

pub(super) fn assert_delta(before: Work, after: Work, probe_expected: bool) {
    for (key, old) in counts(before).as_object().unwrap() {
        let old = old.as_u64().unwrap();
        let new = counts(after).get(key).unwrap().as_u64().unwrap();
        assert!(new >= old, "counter {key} decreased");
    }
    let d = |key: &str| diff(before, after, key);
    assert_eq!(
        d("readback_bytes"),
        d("index_readback_bytes") + d("control_write_bytes") + d("pack_write_bytes")
    );
    assert_eq!(d("index_readback_bytes"), d("index_frame_bytes"));
    assert_eq!(
        (
            d("index_repair_pages"),
            d("index_repair_bytes"),
            d("index_repair_syncs")
        ),
        (0, 0, 0)
    );
    assert!(d("index_write_bytes") <= d("index_frame_bytes"));
    for (actual, c512, c4096) in [
        ("index_write_bytes", "index_write_512", "index_write_4096"),
        ("index_read_bytes", "index_read_512", "index_read_4096"),
        (
            "index_readback_bytes",
            "index_readback_512",
            "index_readback_4096",
        ),
        ("index_probe_bytes", "index_probe_512", "index_probe_4096"),
    ] {
        assert_charge(actual, d(actual), d(c512), d(c4096));
    }
    if probe_expected {
        assert!(d("index_probe_reads") > 0, "missing destination pre-read");
        assert!(d("index_probe_bytes") > 0, "unpriced destination pre-read");
    } else {
        assert_eq!(
            (
                d("index_probe_reads"),
                d("index_probe_bytes"),
                d("index_probe_512"),
                d("index_probe_4096"),
            ),
            (0, 0, 0, 0),
            "unexpected destination pre-read"
        );
    }
    assert_work(after);
}

pub(super) fn structural(w: Work) -> Value {
    logical_work(w)
}

pub(super) fn reconcile(w: Work) -> Value {
    let expected = w.index_readback_bytes + w.control_write_bytes + w.pack_write_bytes;
    json!({
        "index_frame_bytes": w.index_frame_bytes,
        "index_readback_bytes": w.index_readback_bytes,
        "index_readback_minus_frame_bytes": w.index_readback_bytes - w.index_frame_bytes,
        "control_write_bytes": w.control_write_bytes,
        "pack_write_bytes": w.pack_write_bytes,
        "expected_readback_bytes": expected,
        "actual_readback_bytes": w.readback_bytes,
        "reconciled": w.readback_bytes == expected && w.index_readback_bytes == w.index_frame_bytes,
        "probe_reads": w.index_probe_reads,
        "probe_bytes": w.index_probe_bytes,
        "probe_512": w.index_probe_512,
        "probe_4096": w.index_probe_4096,
        "probe_excluded_from_readback": w.readback_bytes == expected,
    })
}

pub(super) fn reconcile_delta(before: Work, after: Work) -> Value {
    let d = |key: &str| diff(before, after, key);
    let frame = d("index_frame_bytes");
    let readback = d("index_readback_bytes");
    let control = d("control_write_bytes");
    let pack = d("pack_write_bytes");
    let expected = readback + control + pack;
    let actual = d("readback_bytes");
    json!({
        "index_frame_bytes": frame,
        "index_readback_bytes": readback,
        "index_readback_minus_frame_bytes": readback - frame,
        "control_write_bytes": control,
        "pack_write_bytes": pack,
        "expected_readback_bytes": expected,
        "actual_readback_bytes": actual,
        "reconciled": actual == expected && readback == frame,
        "probe_reads": d("index_probe_reads"),
        "probe_bytes": d("index_probe_bytes"),
        "probe_512": d("index_probe_512"),
        "probe_4096": d("index_probe_4096"),
        "probe_excluded_from_readback": actual == expected,
    })
}

/// Logical pack identity without layout byte accounting.
pub(super) fn pack_stable<T: serde::Serialize>(pack: &T) -> Value {
    let full = normalized(pack);
    let object = full.as_object().unwrap();
    let mut out = Map::new();
    for key in ["first", "decisions", "placement", "encoding"] {
        if let Some(value) = object.get(key) {
            out.insert(key.to_owned(), value.clone());
        }
    }
    Value::Object(out)
}
