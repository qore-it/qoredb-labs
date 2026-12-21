use super::*;
use qoredb_goals::tournament::protection::{Duty, Observation, Path as Architecture, screen_panel};

fn funding(arm: &Value, pct: u64) {
    let c = &arm["calendar"];
    assert_eq!(c["minimum_dedicated_pct"], pct);
    assert_eq!(c["fully_separate"]["point"]["first_pct"], 297);
    let at = if pct == 0 {
        &c["shared"]
    } else {
        &c["at_minimum"]
    };
    assert_eq!(at["at_300"]["fits"], true);
    if pct != 0 {
        assert_eq!(c["previous"]["at_300"]["fits"], false);
        assert_eq!(
            c["previous"]["point"]["witness"]["failed_scenarios"],
            json!(["branch-drift"])
        );
    }
    for (budget, point) in [(0, &c["shared"]), (pct, at), (100, &c["fully_separate"])] {
        for k in ["pool", "source", "target", "wire", "memory", "space"] {
            let raw = arm["traffic"][k].as_u64().unwrap();
            let fraction = if matches!(k, "memory" | "space") {
                0
            } else {
                budget
            };
            let expected = raw - (raw * fraction / 100);
            assert_eq!(point["load"][k], expected);
            if budget == pct {
                let reserved = c["dedicated_capacity"][k].as_u64().unwrap();
                assert_eq!(expected + 4 * reserved / 5, raw);
                assert!(reserved == 0 || expected + 4 * (reserved - 1) / 5 < raw);
            }
        }
        assert_eq!(
            point["order"],
            1_096_137_903 + point["load"]["wire"].as_u64().unwrap()
        );
        assert_eq!(point["point"]["owners"], 3);
        assert_eq!(point["point"]["lanes"], 8);
        for name in ["at_297", "at_300"] {
            let entries = point[name]["observations"].as_array().unwrap();
            assert_eq!(entries.len(), 7);
            let names = entries
                .iter()
                .map(|r| r["scenario"].as_str().unwrap())
                .collect::<BTreeSet<_>>();
            assert_eq!(
                names,
                BTreeSet::from([
                    "branch-drift",
                    "growth",
                    "local-floor",
                    "clock-only",
                    "grouped",
                    "dispersed",
                    "link-loss"
                ])
            );
            let pass = entries
                .iter()
                .all(|r| r["mask"] == 0 && r["memory_fits"] == true && r["space_fits"] == true);
            assert_eq!(point[name]["fits"], pass);
        }
    }
}

#[test]
fn protection_receipt_keeps_one_allocation_and_external_digest() {
    let prior = inputs();
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("prices"), &prior.priced).unwrap();
    fs::write(root.path().join("routes"), &prior.upstream).unwrap();
    let plan = "../../docs/research/protection-plan.json";
    let note: Value = serde_json::from_slice(include_bytes!(
        "../../../../../docs/research/protection-077.json"
    ))
    .unwrap();
    let path = root.path().join("budget.json");
    let receipt = run(planned(root.path(), "tournament", plan)
        .arg("--out")
        .arg(&path));
    let raw = fs::read(&path).unwrap();
    let report: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(receipt["schema"], "qoredb-goals/protection-receipt/v1");
    assert_eq!(receipt["plan_sha256"], note["change"]["plan_sha256"]);
    assert_eq!(receipt["sha256"], note["evidence_sha256"]);
    assert_eq!(receipt["sha256"], sha256_hex(&raw));
    assert_eq!(
        receipt["frozen_sha256"],
        digest_of(&(&report["plan"], &report["handoff"])).unwrap()
    );
    assert_eq!(receipt["verified"], false);
    assert_eq!(receipt["summary"], report["summary"]);
    for (i, pct) in [0, 95, 99].into_iter().enumerate() {
        let arm = &report["prices"][i];
        funding(arm, pct);
        let points = arm["clocks"].as_array().unwrap();
        assert_eq!(points.len(), if i == 2 { 64 } else { 16 });
        for point in points {
            assert_eq!(point["at_16000"], false);
            assert!(
                point["next_device_busy_ns"].as_u64().unwrap() > 800_000_000
                    || !point["failed_row"].is_null()
            );
            assert_eq!(point["requires_full_separation"], point["link_gbps"] != 100);
        }
    }
    assert_eq!(
        report["unverified_mandatory_checks"]
            .as_array()
            .unwrap()
            .len(),
        49
    );
    assert_eq!(report["summary"]["matched_physical_panels"], 0);
    assert_eq!(report["summary"]["implementation_admitted"], false);
    for flag in [
        "promotion",
        "representative",
        "hardware_verified",
        "deployment_authorized",
        "qualification_evidence",
    ] {
        assert_eq!(report[flag], false);
    }
    let changed = planned(root.path(), "verify-tournament", plan)
        .arg("--report")
        .arg(path)
        .arg("--sha256")
        .arg("0".repeat(64))
        .output()
        .unwrap();
    assert_eq!(changed.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&changed.stderr).contains("protection digest changed"));
}

#[test]
fn measured_panel_cannot_mix_setups_or_replace_tail_by_a_tiny_write() {
    let prior = inputs();
    let duties = [
        Duty::Predecessor,
        Duty::Guarded,
        Duty::Reply,
        Duty::Terminal,
        Duty::Occupancy,
    ];
    let bytes = [30720, 24576, 28672, 2048, 754718720];
    let mut records = std::array::from_fn::<_, 5, _>(|i| Observation {
        setup: [1; 32],
        duty: duties[i],
        bytes: bytes[i],
        ns: [1000, 16000, 16000, 1000, 600_000_000][i],
    });
    let screen = |r: &[Observation]| {
        screen_panel(
            &prior.layout,
            &prior.priced,
            Architecture::Append,
            0,
            100,
            r,
        )
    };
    let within = screen(&records).unwrap();
    assert_eq!(within["margin_ns"], 2894);
    assert_eq!(within["timing_only"], true);
    assert_eq!(within["hardware_verified"], false);
    records[0].setup = [2; 32];
    assert!(screen(&records).is_err());
    records[0].setup = [1; 32];
    records[1].bytes = 4096;
    assert!(screen(&records).is_err());
    records[1].bytes = 24576;
    records[4].ns = 800_000_001;
    assert_eq!(screen(&records).unwrap()["timing_only"], false);
}
