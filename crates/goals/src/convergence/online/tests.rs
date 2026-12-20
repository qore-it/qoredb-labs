use super::cells::{self, Case, Cell, Point, build_cell, paired_summary, sweep};
use super::rows::{Row, Window, charges, push_peak, row_window};
use super::*;
use serde_json::json;

fn synthetic_plan(prices: &[u8], routes: &[u8], receipt: &[u8], space: &str, note: &str) -> Value {
    json!({
        "schema": "qoredb-goals/online-plan/v1",
        "protocol_sha256": sha256_hex(PROTOCOL),
        "prices_sha256": sha256_hex(prices),
        "upstream_sha256": sha256_hex(routes),
        "owner_receipt_sha256": sha256_hex(receipt),
        "delivery_space_sha256": space,
        "delivery_receipt_sha256": note,
        "contexts": CONTEXTS,
        "width": WIDTH,
        "page": PAGE,
        "windows": WINDOWS,
        "repetitions": REPETITIONS,
        "extra_bytes": EXTRA_BYTES,
        "qualification_evidence": false
    })
}

fn validate<'a>(plan: &Value, prices: &[u8], routes: &'a [u8], receipt: &'a [u8]) -> Result<()> {
    let note = delivery_receipt_sha()?;
    validate_plan(plan, prices, routes, receipt, &sha256_hex(b"space"), &note)
}

#[test]
fn plan_pins_and_nonidentical_prices_are_refused() {
    let plan = synthetic_plan(
        b"prices",
        b"routes",
        b"receipt",
        &sha256_hex(b"space"),
        &delivery_receipt_sha().unwrap(),
    );
    assert!(validate(&plan, b"prices", b"routes", b"receipt").is_ok());
    assert_eq!(
        delivery_receipt_sha().unwrap(),
        "8307b9bc3aceabadbf402aa014dec2125fc49d5670dbfa0cc62d8cf7f5fc9bf9"
    );
    for (key, value) in [
        ("schema", json!("qoredb-goals/delivery-plan/v1")),
        ("protocol_sha256", json!(sha256_hex(b"other"))),
        ("prices_sha256", json!(sha256_hex(b"other"))),
        ("upstream_sha256", json!(sha256_hex(b"other"))),
        ("owner_receipt_sha256", json!(sha256_hex(b"other"))),
        ("delivery_space_sha256", json!(sha256_hex(b"other"))),
        ("delivery_receipt_sha256", json!(sha256_hex(b"other"))),
        ("contexts", json!(5)),
        ("width", json!(7)),
        ("page", json!(8192)),
        ("windows", json!(2)),
        ("repetitions", json!(5)),
        ("extra_bytes", json!(524_287)),
        ("qualification_evidence", json!(true)),
    ] {
        let mut changed = plan.clone();
        changed[key] = value;
        assert!(
            validate(&changed, b"prices", b"routes", b"receipt").is_err(),
            "accepted changed {key}"
        );
    }
    let mut missing = plan.clone();
    missing.as_object_mut().unwrap().remove("width");
    assert!(validate(&missing, b"prices", b"routes", b"receipt").is_err());
    assert!(validate(&plan, b"other", b"routes", b"receipt").is_err());
    assert!(validate(&plan, b"prices", b"other", b"receipt").is_err());
    assert!(validate(&plan, b"prices", b"routes", b"other").is_err());
    let frozen: Value = serde_json::from_slice(PLAN).unwrap();
    assert_eq!(frozen["protocol_sha256"], sha256_hex(PROTOCOL));
    assert_eq!(
        frozen["delivery_receipt_sha256"],
        delivery_receipt_sha().unwrap()
    );
}

fn window(shape: &str, ordinal: u64, record: u64, useful: u64) -> Window {
    Window {
        shape: shape.into(),
        ordinal,
        record,
        useful,
    }
}

#[test]
fn online_byte_work_is_added_and_later_reply_is_charged() {
    let later = window("Reply", 2, 24_576, 15_104);
    let view = charges(&later, "view").unwrap();
    let index = charges(&later, "index").unwrap();
    assert_eq!(view.stage, 122_880);
    assert_eq!(view.bind, 16_384);
    assert_eq!(view.retry, 40_960);
    assert_eq!(view.returned, 15_104 + 472);
    assert_eq!(view.extra, 2 * 15_104);
    assert_eq!(index.extra, 2 * (20_480 + 20_480));
    assert_eq!(view.new_bytes, 226_008);
    assert_eq!(index.new_bytes, 277_720);
    let zero = window("Reply", 0, 24_576, 15_104);
    let index0 = charges(&zero, "index").unwrap();
    assert_eq!(index0.returned, 15_104);
    assert_eq!(index0.extra, 2 * 20_480);
    let guarded = window("Guarded", 2, 20_480, 9_440);
    let view2 = charges(&guarded, "view").unwrap();
    let index2 = charges(&guarded, "index").unwrap();
    assert_eq!(view2.stage, 6 * 16_384);
    assert_eq!(view2.retry, 2 * 16_384);
    assert_eq!(view2.new_bytes, 175_776);
    assert_eq!(index2.new_bytes, 189_664);
    assert!(charges(&guarded, "other").is_err());
    assert!(charges(&window("Open", 0, 4_095, 1), "view").is_err());
}

#[test]
fn sustained_rows_use_guarded_two_and_labels_are_unique() {
    let windows = vec![
        window("Reply", 0, 24_576, 15_104),
        window("Guarded", 2, 20_480, 9_440),
    ];
    assert_eq!(
        row_window(&windows, 10, "steady:0:1000").unwrap().record,
        20_480
    );
    assert_eq!(row_window(&windows, 1, "Reply:0").unwrap().useful, 15_104);
    assert!(row_window(&windows, 2, "Open:0").is_err());
    assert!(row_window(&windows, 1, "Nope:0").is_err());
    let duplicate = vec![
        window("Guarded", 2, 20_480, 9_440),
        window("Guarded", 2, 20_480, 9_440),
    ];
    assert!(row_window(&duplicate, 10, "steady:0:0").is_err());
}

fn base_row(
    g: u64,
    pending: bool,
    late: bool,
    path: &'static str,
    label: &str,
    count: u64,
    budget: u64,
) -> Row {
    Row {
        g,
        pending,
        arm: "push".into(),
        late,
        label: label.into(),
        count,
        checks: 0,
        writes: 0,
        bytes: 0,
        order_bps: 1,
        wire_ns: 0,
        turns: 0,
        work: 0,
        budget,
        caller: 0,
        local: 0,
        path: path.into(),
        stage: 0,
        bind: 0,
        retry: 0,
        returned: 0,
        extra: 0,
        new_bytes: 0,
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

#[test]
fn force_boundary_proves_last_next_and_separate_rounding() {
    let case = Case {
        g: 50,
        pending: false,
        path: "index",
        late: false,
    };
    let r = base_row(50, false, false, "index", "R", 1, 32_000);
    let rows = [&r; 14];
    let c = build_cell(case, &rows, point(), true).unwrap();
    assert_eq!(c.max_step_ns, Some(32_000));
    assert_eq!(c.next_ns, 32_001);
    assert_eq!(c.one, [true, true, false]);
    assert_eq!(c.two, [true, false, false]);
    assert!(c.cpu_fit && c.cold_fit);
    let r16 = base_row(50, false, false, "index", "R", 1, 16_000);
    let c16 = build_cell(case, &[&r16; 14], point(), true).unwrap();
    assert_eq!(c16.max_step_ns, Some(16_000));
    assert_eq!(c16.next_ns, 16_001);
    assert_eq!(c16.one, [true, false, false]);
    assert_eq!(c16.two, [false, false, false]);
    let mut rounded = base_row(50, false, false, "index", "R", 1, 2);
    rounded.work = 1;
    rounded.new_bytes = 1;
    assert_eq!(cells::used(&rounded, 0, 0, 8, 0, 0), 2);
    assert_eq!(cells::cpu(&rounded, 0, 0, 8), 2);
    let cround = build_cell(case, &[&rounded; 14], point(), true).unwrap();
    assert_eq!(cround.max_step_ns, Some(0));
    assert_eq!(cround.next_ns, 1);
    let mut zero = base_row(50, false, false, "index", "R", 1, 100);
    zero.local = 101;
    let c0 = build_cell(case, &[&zero; 14], point(), true).unwrap();
    assert_eq!(c0.max_step_ns, None);
    assert_eq!(c0.next_ns, 0);
    assert_eq!(c0.one, [false, false, false]);
    assert_eq!(c0.two, [false, false, false]);
}

fn test_cell(late: bool, path: &'static str, p: Point) -> Cell {
    Cell {
        g: 50,
        pending: false,
        late,
        path,
        check_ns: p.check_ns,
        write_ns: p.write_ns,
        bytes_ns: p.bytes_ns,
        flight_ns: p.flight_ns,
        max_step_ns: Some(0),
        next_ns: 1,
        binding: "R".into(),
        cpu_fit: true,
        cold_fit: true,
        one: [true; 3],
        two: [true; 3],
    }
}

#[test]
fn paired_counts_require_identical_price_and_both_losses() {
    let p1 = Point {
        check_ns: 500,
        write_ns: 500,
        bytes_ns: 4,
        flight_ns: 500,
    };
    let p2 = Point {
        check_ns: 1000,
        ..p1
    };
    let p3 = Point {
        check_ns: 2000,
        ..p1
    };
    let p4 = Point {
        write_ns: 1000,
        ..p1
    };
    let p3b = Point {
        write_ns: 2000,
        ..p3
    };
    let mut cells = vec![
        test_cell(false, "index", p1),
        test_cell(true, "index", p1),
        test_cell(false, "view", p1),
        test_cell(true, "view", p1),
        test_cell(false, "index", p2),
        test_cell(false, "view", p2),
        test_cell(true, "view", p2),
        test_cell(false, "index", p3),
        test_cell(true, "index", p3),
        test_cell(false, "view", p3),
        test_cell(true, "view", p3b),
        test_cell(false, "index", p4),
    ];
    let summary = paired_summary(&cells).unwrap();
    let counts = &summary["by_step"][0]["links"]["50"]["serial"]["one"];
    assert_eq!(counts["both"], 1);
    assert_eq!(counts["view_only"], 1);
    assert_eq!(counts["index_only"], 1);
    assert_eq!(counts["neither"], 1);
    cells.remove(1);
    let summary = paired_summary(&cells).unwrap();
    let counts = &summary["by_step"][0]["links"]["50"]["serial"]["one"];
    assert_eq!(counts["both"], 0);
    assert_eq!(counts["view_only"], 2);
    assert_eq!(counts["index_only"], 1);
    assert_eq!(counts["neither"], 1);
}

#[test]
fn cold_control_checks_all_seven_scenarios_per_link() {
    let audit = json!({
        "fits": true,
        "observations": (0..7).map(|_| json!({"resource":0,"memory_fits":true})).collect::<Vec<_>>()
    });
    let report = json!({
        "schema": "qoredb-goals/upstream-owner-reprice/v1",
        "prices": [
            {"route":"one-cycle","priority":"foreground","service":6,"shared_gbps":50,
             "points":[{"audit":audit}]},
            {"route":"two-fixed","priority":"foreground","service":7,"shared_gbps":100,
             "points":[{"audit":{"fits":false,"observations":(0..7).map(|_| json!({"resource":32,"memory_fits":false})).collect::<Vec<_>>()}}]}
        ]
    });
    assert!(cells::cold_fit(&report, 50).unwrap());
    assert!(!cells::cold_fit(&report, 100).unwrap());
    assert!(cells::cold_fit(&report, 75).is_err());
    let mut good = report;
    good["prices"][1]["points"][0]["audit"]["fits"] = json!(true);
    good["prices"][1]["points"][0]["audit"]["observations"] = json!(
        (0..7)
            .map(|_| json!({"resource":0,"memory_fits":true}))
            .collect::<Vec<_>>()
    );
    assert!(cells::cold_fit(&good, 100).unwrap());
    good["prices"][0]["points"][0]["audit"]["observations"] = json!([]);
    assert!(cells::cold_fit(&good, 50).is_err());
    assert!(cells::cold_fit(&good, 100).unwrap());
}

#[test]
fn sweep_is_complete_and_force_counts_partition_prices() {
    let mut rows = Vec::with_capacity(224);
    for g in [50u64, 100] {
        for pending in [false, true] {
            for late in [false, true] {
                for path in ["index", "view"] {
                    for i in 0..14 {
                        rows.push(base_row(
                            g,
                            pending,
                            late,
                            path,
                            &format!("R{i}"),
                            1,
                            32_000,
                        ));
                    }
                }
            }
        }
    }
    assert_eq!(rows.len(), 224);
    let (cells, summary) = sweep(&rows, [("index", [true, true]), ("view", [true, true])]).unwrap();
    assert_eq!(cells.len(), 2304);
    assert_eq!(summary["rows"], 224);
    assert_eq!(summary["groups"], 16);
    assert_eq!(summary["cells"], 2304);
    assert_eq!(cells[0].max_step_ns, Some(32_000));
    assert_eq!(cells[0].next_ns, 32_001);
    for step in 0..3 {
        for g in ["50", "100"] {
            for pending in ["serial", "pending"] {
                for force in ["one", "two"] {
                    let c = &summary["joint"]["by_step"][step]["links"][g][pending][force];
                    let sum = c["both"].as_u64().unwrap()
                        + c["view_only"].as_u64().unwrap()
                        + c["index_only"].as_u64().unwrap()
                        + c["neither"].as_u64().unwrap();
                    assert_eq!(sum, 144);
                }
            }
        }
    }
    assert_eq!(
        summary["joint"]["by_step"][0]["links"]["50"]["serial"]["one"]["both"],
        json!(144)
    );
    assert_eq!(
        summary["joint"]["by_step"][1]["links"]["50"]["serial"]["one"]["both"],
        json!(144)
    );
    assert_eq!(
        summary["joint"]["by_step"][1]["links"]["50"]["serial"]["two"]["neither"],
        json!(144)
    );
    assert_eq!(
        summary["joint"]["by_step"][2]["links"]["50"]["serial"]["one"]["neither"],
        json!(144)
    );
    let mut bad = rows[0].clone();
    bad.order_bps = PUSH_PEAK - 1;
    assert!(push_peak(&[bad]).is_err());
    let mut peak = rows[0].clone();
    peak.order_bps = PUSH_PEAK;
    assert_eq!(push_peak(&[peak]).unwrap(), PUSH_PEAK);
}
