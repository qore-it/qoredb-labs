//! Cleft: resident sorted-route advice lower bound for one scope.

#[path = "cleft/advice.rs"]
mod advice;
#[path = "cleft/finite.rs"]
mod finite;
#[path = "folio_pilot/logs.rs"]
mod logs;
#[path = "cleft/packed.rs"]
mod packed;
#[path = "cleft/report.rs"]
mod report;

use qoredb_goals::canonical::sha256_hex;
use serde_json::Value;

const PLAN: &[u8] = include_bytes!("../../../docs/research/cleft-protocol.md");
const SHUTTLE: &[u8] = include_bytes!("../../../docs/research/shuttle-protocol.md");
const OLD_NAMES: [u64; 2] = [3_586_439_360_000, 17_994_439_360_000];

#[test]
fn resident_route_information_bound() {
    let protocol = sha256_hex(PLAN);
    let shuttle = sha256_hex(SHUTTLE);
    let finite = finite::verify();
    let value = report::build(&protocol, &shuttle, finite);
    assert_eq!(value["marker"].as_str(), Some("QOREDB_CLEFT"));
    assert_eq!(value["schema"].as_str(), Some("qoredb-goals/cleft/v1"));
    assert_eq!(value["protocol_sha256"].as_str(), Some(protocol.as_str()));
    assert_eq!(
        value["shuttle_protocol_sha256"].as_str(),
        Some(shuttle.as_str())
    );
    assert_eq!(value["synthetic"], true);
    assert_eq!(value["hardware_timing"], false);
    assert_eq!(value["promotion"], false);
    assert_eq!(value["qualification_evidence"], false);
    assert_eq!(value["deployment_authorized"], false);
    assert_eq!(value["model"]["scope"].as_u64(), Some(1));
    assert_eq!(value["model"]["key_bits"].as_u64(), Some(128));

    let rows = value["rows"].as_array().expect("rows array");
    assert_eq!(rows.len(), 2);
    for (row, (index, expected)) in rows.iter().zip(OLD_NAMES.iter().enumerate()) {
        assert_eq!(row["pb"].as_u64(), Some([2, 10][index]));
        assert_eq!(row["old_names"].as_u64(), Some(*expected));
        assert_eq!(row["scope"].as_u64(), Some(1));
        let cases = row["cases"].as_array().expect("cases");
        assert_eq!(cases.len(), 32);
        for item in cases {
            let n = u128::from(*expected);
            let b = u128::from(item["b"].as_u64().unwrap());
            let r = u128::from(item["r"].as_u64().unwrap());
            assert_eq!(
                item["bytes"].as_u64(),
                Some(u64::try_from(advice::bytes(n, b, r)).unwrap())
            );
            assert_eq!(item["capacities_nonbinding"].as_bool(), Some(true));
        }
        assert!(!row["thresholds_b"].as_array().unwrap().is_empty());
        assert!(!row["thresholds_r"].as_array().unwrap().is_empty());
        assert!(!row["scope_thresholds"].as_array().unwrap().is_empty());
        assert!(
            !row["separator_control"]["rows"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }

    let one_page = value["one_page"].as_array().expect("one_page array");
    assert_eq!(one_page.len(), 29);
    for (index, item) in one_page.iter().enumerate() {
        let b = 4 + index as u64;
        assert_eq!(item["b"].as_u64(), Some(b));
        assert_eq!(item["r"].as_u64(), Some(1));
        assert_eq!(item["pb"].as_u64(), Some(2));
        assert_eq!(
            item["bytes"].as_u64(),
            Some(u64::try_from(advice::bytes(u128::from(OLD_NAMES[0]), u128::from(b), 1)).unwrap())
        );
    }
    let capacity = &value["finite"]["capacity"];
    assert!(capacity["unbalanced_strict_smaller"].as_u64().unwrap() > 0);
    assert!(capacity["equalized_capacity_grids"].as_u64().unwrap() > 0);
    let routes = &value["finite"]["unknown_advice"];
    assert!(routes["checked"].as_u64().unwrap() >= 5);
    assert_eq!(
        value["finite"]["small_controls"]["monotonicity"]["max_covered_nonmonotone"].as_u64(),
        Some(3)
    );
    assert_eq!(
        value["finite"]["small_controls"]["monotonicity"]["max_covered_monotone"].as_u64(),
        Some(1)
    );
    let compact = serde_json::to_string(&value).expect("compact json");
    let reparsed: Value = serde_json::from_str(&compact).expect("json parses");
    assert_eq!(reparsed, value);
    println!("\nQOREDB_CLEFT {compact}");
}
