use super::*;
use qoredb_goals::convergence::causal::portfolio::inventory;
use std::collections::{BTreeMap, BTreeSet};

type Key = (String, u64, bool, bool);

fn row_by_key<'a>(
    rows: &'a [inventory::Row],
    label: &str,
    g: u64,
    pending: bool,
    late: bool,
) -> &'a inventory::Row {
    rows.iter()
        .find(|r| r.label == label && r.g == g && r.pending == pending && r.late == late)
        .unwrap()
}

#[test]
fn inventory_reconstructs_all_d069_base_index_primitive_rows() {
    let input = inputs();
    let rows = inventory::rows(&input.layout, &input.priced).unwrap();
    assert_eq!(rows.len(), 112);
    let mut keys = BTreeSet::new();
    for row in &rows {
        assert!(keys.insert((row.label.clone(), row.g, row.pending, row.late)));
    }

    let raw_rows = input.layout["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["arm"] == "base" && r["path"] == "index")
        .collect::<Vec<_>>();
    assert_eq!(raw_rows.len(), 112);
    let mut raw_by_key: BTreeMap<Key, &Value> = BTreeMap::new();
    for raw in raw_rows {
        let key = (
            raw["label"].as_str().unwrap().to_string(),
            raw["g"].as_u64().unwrap(),
            raw["pending"].as_bool().unwrap(),
            raw["late"].as_bool().unwrap(),
        );
        assert!(raw_by_key.insert(key, raw).is_none());
    }
    assert_eq!(raw_by_key.len(), 112);

    for row in &rows {
        let key = (row.label.clone(), row.g, row.pending, row.late);
        let raw = raw_by_key.get(&key).unwrap();
        let h = row.h;
        assert_eq!(raw["extra"].as_u64().unwrap(), 2 * h + 8_192);
        assert_eq!(raw["bytes"].as_u64().unwrap(), row.wire_bytes);
        assert_eq!(raw["wire_ns"].as_u64().unwrap(), row.wire_ns);
        assert_eq!(raw["checks"].as_u64().unwrap(), row.checks);
        assert_eq!(raw["turns"].as_u64().unwrap(), row.checks + 3);
        assert_eq!(raw["caller"].as_u64().unwrap(), row.caller);
        assert_eq!(raw["budget"].as_u64().unwrap(), row.budget);
        assert_eq!(
            raw["work"].as_u64().unwrap(),
            (8 + 2 * u64::from(row.late) + 1) * (h + 4_096)
        );
        assert_eq!(
            raw["local"].as_u64().unwrap(),
            row.count * (2_000 + 5_000 + (8 + row.probes) * 200 + 1_000 * row.reads)
        );
        let later = matches!(row.label.as_str(), "Reply:1" | "Reply:2");
        let useful = if h == 16_384 { 9_440 } else { 15_104 };
        let online = 10 * h + 4 * 4_096 + useful + if later { 472 + 40_960 } else { 0 };
        assert_eq!(raw["online"].as_u64().unwrap(), online);
        let original = if later { 11 } else { 2 };
        assert_eq!(
            row.checks,
            if row.pending && later {
                original - 6
            } else {
                original
            }
        );
        assert_eq!(row.reads, if later { 11 } else { 2 });
    }

    let value = serde_json::to_value(&rows[0]).unwrap();
    for field in ["local", "work", "online"] {
        assert!(value.get(field).is_none());
    }
    assert_eq!(value.as_object().unwrap().len(), 13);

    let open = row_by_key(&rows, "Open:0", 50, false, false);
    assert_eq!(
        (
            open.h,
            open.probes,
            open.reads,
            open.wire_bytes,
            open.wire_ns,
            open.checks,
            open.caller,
            open.budget,
        ),
        (20_480, 0, 2, 53_809, 8_614, 2, 0, 120_832)
    );
    let reply = row_by_key(&rows, "Reply:1", 50, false, false);
    assert_eq!(
        (
            reply.h,
            reply.probes,
            reply.reads,
            reply.wire_bytes,
            reply.wire_ns,
            reply.checks,
            reply.caller,
            reply.budget,
        ),
        (20_480, 1, 11, 56_418, 9_040, 11, 16_000, 120_832)
    );
    let pending = row_by_key(&rows, "Reply:1", 50, true, false);
    assert_eq!(
        (
            pending.checks,
            pending.wire_bytes,
            pending.wire_ns,
            pending.caller,
        ),
        (5, 56_418, 9_040, 16_000)
    );
    let guarded = row_by_key(&rows, "Guarded:1", 50, false, false);
    assert_eq!(
        (
            guarded.h,
            guarded.probes,
            guarded.reads,
            guarded.wire_bytes,
            guarded.wire_ns,
            guarded.budget,
        ),
        (16_384, 4, 2, 45_629, 7_305, 75_520)
    );
    let reply100 = row_by_key(&rows, "Reply:1", 100, false, false);
    assert_eq!((reply100.wire_bytes, reply100.wire_ns), (56_418, 4_527));
    let steady = row_by_key(&rows, "steady:0:1000", 50, false, false);
    assert_eq!(
        (
            steady.count,
            steady.checks,
            steady.probes,
            steady.reads,
            steady.h,
            steady.wire_bytes,
            steady.wire_ns,
            steady.budget,
        ),
        (12_563, 2, 4, 2, 16_384, 45_633, 7_306, 800_000_000)
    );
}

#[test]
fn grid_matches_the_144_d069_price_points() {
    let grid = inventory::grid();
    assert_eq!(grid.len(), 144);
    assert_eq!(grid[0], [500, 500, 4, 500]);
    assert_eq!(grid[143], [2000, 2000, 32, 2000]);
    let unique = grid.iter().copied().collect::<BTreeSet<_>>();
    assert_eq!(unique.len(), 144);

    let input = inputs();
    let mut cells = BTreeSet::new();
    for cell in input.layout["cells"].as_array().unwrap() {
        if cell["arm"] != "base" || cell["path"] != "index" {
            continue;
        }
        cells.insert([
            cell["check_ns"].as_u64().unwrap(),
            cell["write_ns"].as_u64().unwrap(),
            cell["bytes_ns"].as_u64().unwrap(),
            cell["flight_ns"].as_u64().unwrap(),
        ]);
    }
    assert_eq!(cells, unique);
}

#[test]
fn calendars_returns_compact_cold_and_enforces_pins_and_bounds() {
    let input = inputs();
    let cold = inventory::calendars(&input.priced, 0).unwrap();
    assert_eq!(
        cold["calendars"],
        json!([
            "branch-drift",
            "clock-only",
            "dispersed",
            "grouped",
            "growth",
            "link-loss",
            "local-floor"
        ])
    );
    assert_eq!(cold["order"].as_u64(), Some(1_083_273_391));
    let links = cold["links"].as_array().unwrap();
    assert_eq!(links.len(), 2);
    assert_eq!(links[0]["g"].as_u64(), Some(50));
    assert_eq!(links[0]["fits"].as_bool(), Some(false));
    assert_eq!(links[1]["g"].as_u64(), Some(100));
    assert_eq!(links[1]["fits"].as_bool(), Some(true));
    for (index, owners, lanes) in [(0, 2, 11), (1, 3, 8), (2, 6, 4)] {
        let point = &links[1]["allocations"].as_array().unwrap()[index];
        assert_eq!(point["owners"].as_u64(), Some(owners));
        assert_eq!(point["lanes"].as_u64(), Some(lanes));
        assert_eq!(point["first_pct"].as_u64(), Some(297));
        assert_eq!(point["failure"]["pct"].as_u64(), Some(296));
        assert_eq!(point["failure"]["kind"], "preceding_failure");
    }
    for point in links[0]["allocations"].as_array().unwrap() {
        assert!(point["first_pct"].is_null());
        assert_eq!(point["failure"]["kind"], "max_cap_failure");
        assert_eq!(point["failure"]["pct"].as_u64(), Some(300));
    }

    let one = inventory::calendars(&input.priced, 1).unwrap();
    assert_eq!(one["order"].as_u64(), Some(1_083_273_391 + 12_563));
    assert_eq!(one["links"], cold["links"]);
    let max = inventory::calendars(&input.priced, 65_536).unwrap();
    assert_eq!(max["order"].as_u64(), Some(1_083_273_391 + 65_536 * 12_563));
    assert!(inventory::calendars(&input.priced, 65_537).is_err());

    let mut priced = input.priced.clone();
    priced.push(b' ');
    assert!(inventory::calendars(&priced, 0).is_err());
    let mut layout = input.layout.clone();
    layout["tamper"] = json!(true);
    assert!(inventory::rows(&layout, &input.priced).is_err());
    assert!(inventory::rows(&input.layout, &priced).is_err());
}
