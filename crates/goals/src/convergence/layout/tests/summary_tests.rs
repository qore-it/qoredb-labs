use super::super::cells::{Cell, Point};
use super::super::summary;
use super::cold_all;

fn test_cell(
    arm: &'static str,
    path: &'static str,
    late: bool,
    p: Point,
    max: Option<u64>,
    one: [bool; 3],
    two: [bool; 3],
) -> Cell {
    Cell {
        arm,
        g: 50,
        pending: false,
        path,
        late,
        check_ns: p.check_ns,
        write_ns: p.write_ns,
        bytes_ns: p.bytes_ns,
        flight_ns: p.flight_ns,
        max_step_ns: max,
        next_ns: max.map_or(0, |n| n + 1),
        binding: "R".into(),
        cpu_fit: true,
        cold_fit: true,
        one,
        two,
    }
}

#[test]
fn joint_summary_distinguishes_lost_and_added_against_base() {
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
    let yes = [true, true, false];
    let no = [false, false, false];
    let late_only = [false, true, false];
    let mut cells = Vec::new();
    for path in ["index", "view"] {
        cells.push(test_cell("grant", path, false, p1, Some(40_000), yes, no));
        cells.push(test_cell("grant", path, true, p1, Some(5000), no, no));
        for late in [false, true] {
            cells.push(test_cell("base", path, late, p1, Some(34_000), yes, no));
            cells.push(test_cell("base", path, late, p2, Some(10_000), no, no));
            cells.push(test_cell(
                "slices",
                path,
                late,
                p2,
                Some(40_000),
                late_only,
                no,
            ));
        }
    }
    let summary = summary::build(&[], &cells, &cold_all()).unwrap();
    let groups = summary["joint"]["groups"].as_array().unwrap();
    let find = |arm: &str, path: &str, force: u64| {
        groups
            .iter()
            .find(|group| {
                group["arm"] == arm
                    && group["path"] == path
                    && group["link"] == 50
                    && group["pending"] == false
                    && group["force"] == force
            })
            .unwrap()
    };
    let base = find("base", "index", 1);
    assert_eq!(base["counts"]["16000"], 1);
    assert_eq!(base["counts"]["32000"], 1);
    assert_eq!(base["max_step_ns"], 34_000);
    let grant = find("grant", "index", 1);
    assert_eq!(grant["counts"]["16000"], 0);
    assert_eq!(grant["lost_vs_base"]["16000"], 1);
    assert_eq!(grant["max_step_ns"], 5000);
    assert_eq!(grant["max_step_lost_vs_base"], true);
    assert_eq!(grant["max_step_added_vs_base"], false);
    let slices = find("slices", "index", 1);
    assert_eq!(slices["counts"]["32000"], 1);
    assert_eq!(slices["added_vs_base"]["32000"], 1);
    assert_eq!(slices["lost_vs_base"]["32000"], 1);
    assert_eq!(slices["max_step_ns"], 40_000);
    assert_eq!(slices["max_step_added_vs_base"], true);
    let paired = &summary["joint"]["by_step"][0]["arms"]["base"]["50"]["serial"]["one"];
    assert_eq!(paired["both"], 1);
    assert_eq!(paired["neither"], 1);
    assert_eq!(summary["groups"], 12);
}
