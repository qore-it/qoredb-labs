use super::cells::{Case, Point};
use super::rows::{self, SourceRow};
use super::*;
use crate::TaskKey;
use serde_json::{Value, json};
use std::collections::BTreeSet;

mod cell_tests;
mod summary_tests;

fn synthetic_plan() -> LayoutPlan {
    LayoutPlan {
        schema: "qoredb-goals/layout-plan/v1".into(),
        task: TaskKey::new("qoredb.multi-pb", "whole-architecture-convergence"),
        protocol_sha256: sha256_hex(PROTOCOL),
        online_space_sha256: sha256_hex(b"space"),
        online_receipt_sha256: online_receipt_sha().unwrap(),
        prices_sha256: sha256_hex(b"prices"),
        upstream_sha256: sha256_hex(b"routes"),
        owner_receipt_sha256: sha256_hex(b"receipt"),
        width: WIDTH,
        contexts: CONTEXTS,
        windows: WINDOWS,
        repetitions: REPETITIONS,
        extra_bytes: EXTRA_BYTES,
        request_cap: REQUEST_CAP,
        reply_cap: REPLY_CAP,
        view_ns: VIEW_NS,
        complete_header: COMPLETE_HEADER,
        slice_header: SLICE_HEADER,
        qualification_evidence: false,
    }
}

fn validate(p: &LayoutPlan) -> Result<()> {
    validate_plan(
        p,
        b"prices",
        b"routes",
        b"receipt",
        &sha256_hex(b"space"),
        &online_receipt_sha()?,
    )
}

#[test]
fn plan_pins_and_full_schema_are_refused() {
    assert!(validate(&synthetic_plan()).is_ok());
    assert_eq!(
        online_receipt_sha().unwrap(),
        "c0bfa38cbef24e08cf36b47149ca2dea1527176c55d6cd155597661a1ff45dbf"
    );
    macro_rules! refuse {
        ($field:ident: $value:expr) => {{
            let mut p = synthetic_plan();
            p.$field = $value;
            assert!(
                validate(&p).is_err(),
                concat!("accepted changed ", stringify!($field))
            );
        }};
    }
    refuse!(schema: "qoredb-goals/online-plan/v1".into());
    refuse!(protocol_sha256: sha256_hex(b"other"));
    refuse!(online_space_sha256: sha256_hex(b"other"));
    refuse!(online_receipt_sha256: sha256_hex(b"other"));
    refuse!(prices_sha256: sha256_hex(b"other"));
    refuse!(upstream_sha256: sha256_hex(b"other"));
    refuse!(owner_receipt_sha256: sha256_hex(b"other"));
    refuse!(width: 7);
    refuse!(contexts: 5);
    refuse!(windows: 2);
    refuse!(repetitions: 5);
    refuse!(extra_bytes: EXTRA_BYTES + 1);
    refuse!(request_cap: 383);
    refuse!(reply_cap: 1279);
    refuse!(view_ns: 999);
    refuse!(complete_header: 511);
    refuse!(slice_header: 70);
    refuse!(qualification_evidence: true);
    refuse!(task: TaskKey::new("bad task", "family"));
    let mut p = synthetic_plan();
    p.width = 7;
    assert!(
        validate_plan(
            &p,
            b"prices",
            b"routes",
            b"receipt",
            &sha256_hex(b"space"),
            &online_receipt_sha().unwrap()
        )
        .is_err()
    );
    for (prices, routes, receipt) in [
        (
            b"other".as_slice(),
            b"routes".as_slice(),
            b"receipt".as_slice(),
        ),
        (
            b"prices".as_slice(),
            b"other".as_slice(),
            b"receipt".as_slice(),
        ),
        (
            b"prices".as_slice(),
            b"routes".as_slice(),
            b"other".as_slice(),
        ),
    ] {
        assert!(
            validate_plan(
                &synthetic_plan(),
                prices,
                routes,
                receipt,
                &sha256_hex(b"space"),
                &online_receipt_sha().unwrap()
            )
            .is_err()
        );
    }
    let frozen: LayoutPlan = serde_json::from_slice(PLAN).unwrap();
    assert_eq!(frozen.protocol_sha256, sha256_hex(PROTOCOL));
    assert_eq!(frozen.online_receipt_sha256, online_receipt_sha().unwrap());
    assert_eq!(
        frozen.online_space_sha256,
        "5f2e83944fdddc9eb6fd34bde045a7828757d905a8b87406bfb54f35d89d6aa0"
    );
    let mut raw: Value = serde_json::from_slice(PLAN).unwrap();
    raw.as_object_mut().unwrap().remove("slice_header");
    assert!(serde_json::from_value::<LayoutPlan>(raw).is_err());
    let mut raw: Value = serde_json::from_slice(PLAN).unwrap();
    raw["extra"] = json!(1);
    assert!(serde_json::from_value::<LayoutPlan>(raw).is_err());
    assert!(online_receipt_sha().is_ok());
}

fn source() -> SourceRow {
    SourceRow {
        arm: "push".into(),
        g: 50,
        pending: false,
        late: false,
        label: "Guarded:0".into(),
        budget: 100_000,
        count: 1,
        checks: 5,
        writes: 3,
        turns: 8,
        caller: 16_000,
        local: 19_000,
        bytes: 10_000,
        wire_ns: 1000,
        work: 1000,
        new_bytes: 2000,
        stage: 6 * 16_384,
        path: "index".into(),
    }
}

#[test]
fn row_model_prices_grants_headers_and_codec() {
    let s = source();
    let base = rows::expand(&s, "base").unwrap();
    assert_eq!((base.grants, base.auth_ns), (0, 0));
    assert_eq!(
        (base.bytes, base.wire_ns, base.order_bps),
        (10_000, 1000, 80_000_000)
    );
    assert_eq!((base.ledger, base.codec, base.extra), (40_960, 0, 40_960));
    assert_eq!((base.work, base.online), (1000, 2000));
    assert_eq!(
        (base.checks, base.turns, base.caller, base.local),
        (5, 8, 16_000, 19_000)
    );
    let grant = rows::expand(&s, "grant").unwrap();
    assert_eq!((grant.grants, grant.auth_ns), (1, 1000));
    assert_eq!(
        (grant.bytes, grant.wire_ns, grant.order_bps),
        (11_760, 1281, 94_080_000)
    );
    assert_eq!(
        (grant.ledger, grant.codec, grant.extra),
        (40_960, 0, 40_960)
    );
    let slices = rows::expand(&s, "slices").unwrap();
    assert_eq!((slices.grants, slices.auth_ns), (0, 0));
    assert_eq!((slices.bytes, slices.wire_ns), (10_000, 1000));
    assert_eq!(
        (slices.ledger, slices.codec, slices.extra),
        (33_904, 49_152, 83_056)
    );
    let mut late = s.clone();
    late.late = true;
    let both = rows::expand(&late, "both").unwrap();
    assert_eq!((both.grants, both.auth_ns), (1, 2000));
    assert_eq!(
        (both.ledger, both.codec, both.extra),
        (33_904, 65_536, 99_440)
    );
    let mut later = s.clone();
    later.label = "Reply:2".into();
    later.late = true;
    let later_both = rows::expand(&later, "both").unwrap();
    assert_eq!((later_both.grants, later_both.auth_ns), (9, 18_000));
    assert_eq!(later_both.bytes, 10_000 + 9 * 1760);
    assert_eq!(later_both.wire_ns, 1000 + 9 * 281);
    assert_eq!(later_both.order_bps, 206_720_000);
    let mut pending = later.clone();
    pending.pending = true;
    let pending_both = rows::expand(&pending, "both").unwrap();
    assert_eq!((pending_both.grants, pending_both.auth_ns), (2, 4000));
    assert_eq!(pending_both.bytes, 10_000 + 2 * 1760);
    assert_eq!(pending_both.wire_ns, 1000 + 2 * 281);
    let mut g100 = s.clone();
    g100.g = 100;
    let g100_grant = rows::expand(&g100, "grant").unwrap();
    assert_eq!(g100_grant.wire_ns, 1000 + 141);
    for label in ["Reply:0", "Reply:1", "Reply:2", "Guarded:2"] {
        assert_eq!(rows::grant_count("base", label, false).unwrap(), 0);
        assert_eq!(rows::grant_count("slices", label, false).unwrap(), 0);
    }
    assert_eq!(rows::grant_count("grant", "Reply:0", false).unwrap(), 1);
    assert_eq!(rows::grant_count("grant", "Reply:1", false).unwrap(), 9);
    assert_eq!(rows::grant_count("both", "Reply:2", false).unwrap(), 9);
    assert_eq!(rows::grant_count("grant", "Reply:1", true).unwrap(), 2);
    assert_eq!(rows::grant_count("both", "Guarded:2", true).unwrap(), 1);
    assert!(rows::grant_count("other", "Reply:1", false).is_err());
    assert!(rows::wire_delta(75, 1).is_err());
    assert!(rows::order_bps(1, 1, 0).is_err());
    let keys = serde_json::to_value(&grant).unwrap();
    let expected: BTreeSet<&str> = [
        "arm",
        "g",
        "pending",
        "path",
        "late",
        "label",
        "budget",
        "count",
        "checks",
        "turns",
        "caller",
        "local",
        "grants",
        "auth_ns",
        "bytes",
        "wire_ns",
        "order_bps",
        "work",
        "online",
        "ledger",
        "codec",
        "extra",
    ]
    .into_iter()
    .collect();
    assert_eq!(
        keys.as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        expected
    );
}

#[test]
fn row_model_refuses_malformed_d068_rows_and_missing_peaks() {
    let mut bad = source();
    bad.stage = 1;
    assert!(rows::expand(&bad, "base").is_err());
    let mut zero = source();
    zero.stage = 0;
    zero.budget = 100_000;
    let zero_row = rows::expand(&zero, "base").unwrap();
    assert_eq!((zero_row.ledger, zero_row.extra), (8192, 8192));
    let mut bad = source();
    bad.g = 40;
    assert!(rows::expand(&bad, "base").is_err());
    let mut bad = source();
    bad.path = "other".into();
    assert!(rows::expand(&bad, "base").is_err());
    let mut bad = source();
    bad.count = 0;
    assert!(rows::expand(&bad, "base").is_err());
    let mut bad = source();
    bad.budget = 0;
    assert!(rows::expand(&bad, "base").is_err());
    let mut bad = source();
    bad.arm = "fetch".into();
    assert!(rows::expand(&bad, "base").is_err());
    let mut bad = source();
    bad.turns = 7;
    assert!(rows::expand(&bad, "base").is_err());
    let mut bad = source();
    bad.checks = 6;
    bad.turns = 5;
    bad.writes = 0;
    assert!(rows::expand(&bad, "base").is_err());
    assert!(rows::build(&json!({"rows": []})).is_err());
    let base = rows::expand(&source(), "base").unwrap();
    let mut rows = Vec::new();
    for (arm, rate) in [
        ("base", BASE_PEAK),
        ("slices", BASE_PEAK),
        ("grant", GRANT_PEAK),
        ("both", GRANT_PEAK),
    ] {
        let mut r = base.clone();
        r.arm = arm;
        r.order_bps = rate;
        rows.push(r);
    }
    assert_eq!(rows::peaks(&rows).unwrap(), (BASE_PEAK, GRANT_PEAK));
    rows[0].order_bps = BASE_PEAK - 1;
    rows[1].order_bps = BASE_PEAK - 1;
    assert!(rows::peaks(&rows).is_err());
}

fn base_row(
    arm: &'static str,
    g: u64,
    pending: bool,
    path: &'static str,
    late: bool,
    label: &str,
) -> rows::Row {
    rows::Row {
        arm,
        g,
        pending,
        path,
        late,
        label: label.into(),
        budget: 32_000,
        count: 1,
        checks: 0,
        turns: 0,
        caller: 0,
        local: 0,
        grants: 0,
        auth_ns: 0,
        bytes: 0,
        wire_ns: 0,
        order_bps: 1,
        work: 0,
        online: 0,
        ledger: 0,
        codec: 0,
        extra: 0,
    }
}

fn point() -> Point {
    Point {
        check_ns: 500,
        write_ns: 500,
        bytes_ns: 8,
        flight_ns: 500,
    }
}

fn case(arm: &'static str) -> Case {
    Case {
        arm,
        g: 50,
        pending: false,
        path: "index",
        late: false,
    }
}

fn cold_all() -> [(&'static str, [bool; 2]); 4] {
    [
        ("base", [true, true]),
        ("grant", [true, true]),
        ("slices", [true, true]),
        ("both", [true, true]),
    ]
}
