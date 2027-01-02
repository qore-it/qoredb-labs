//! Independent release panel audit for the Catamaran comparison.
#[path = "catamaran/banks.rs"]
mod banks;
#[path = "catamaran/publication.rs"]
mod publication;
#[cfg(test)]
#[path = "catamaran/tests.rs"]
mod tests;
use super::convoy::{self, evidence, ledger, model, number, verdict};
use super::{protocol, scratch};
use serde_json::{Value, json};

const PLAN: &[u8] = include_bytes!("../../../../../docs/research/catamaran-protocol.md");
const CHECKED: usize = convoy::CHECKED;
const ORDER: [(&str, bool); 8] = [
    ("Serial", false),
    ("Twin", false),
    ("Twin", true),
    ("Serial", true),
    ("Serial", true),
    ("Twin", true),
    ("Twin", false),
    ("Serial", false),
];
const PANEL: convoy::Panel = convoy::Panel {
    prefix: "catamaran",
    order: ORDER,
    mirrored: Some(banks::check_selection),
};

fn assess(data: &[evidence::ArmData], traces: &[publication::PublicationStats]) -> Value {
    let stats: Vec<_> = data.iter().map(verdict::analyze_arm).collect();
    let mut arms = vec![];
    for (i, s) in stats.iter().enumerate() {
        let row = &data[i].row;
        let mut report = verdict::arm_json(s, row);
        let publication = &traces[i];
        let twin = s.variant == "Twin";
        let dirty = number(row, "dirty_peak");
        assert_eq!(dirty > 0, twin);
        assert!(dirty <= 256 << 20);
        assert_eq!(number(row, "local_recovery_us") > 0, twin);
        assert_eq!(
            publication.folds.met(),
            number(&row["clock"], "applied") == model::OFFERS - 2
        );
        report["publication"] = json!({
            "folds":publication.folds,"rounds":publication.rounds,
            "dirty_peak":dirty, "local_recovery_us":row["local_recovery_us"],
            "recovery_us":row["recovery_us"],
        });
        arms.push(report);
    }
    let mut pairs = vec![];
    for (a, b) in [(0, 1), (3, 2), (4, 5), (7, 6)] {
        let (serial, twin) = (&stats[a], &stats[b]);
        assert_eq!((serial.variant, twin.variant), ("Serial", "Twin"));
        assert_eq!(serial.busy, twin.busy);
        let rounds = &traces[b].rounds;
        let admitted = serial.evidence && twin.evidence;
        let faster = twin.service_ns < serial.service_ns;
        let p99 = twin.scheduled_p99_ns <= serial.scheduled_p99_ns;
        let useful = twin.timely_useful_bytes >= serial.timely_useful_bytes
            && twin.timely_useful_writes >= serial.timely_useful_writes;
        let overlap = rounds.true_overlap() && rounds.sync_overlap();
        pairs.push(json!({
            "serial":a,"twin":b,"admitted":admitted,"less_active":faster,
            "p99_not_worse":p99,"useful":useful,"overlap":overlap,
            "passed":admitted && faster && p99 && useful && overlap && twin.operating_gate,
        }));
    }
    json!({"arms":arms,"pairs":pairs,"all_passed":pairs.iter().all(|p|p["passed"]==true),
        "protocol_sha256":protocol(PLAN),"schema":"qoredb-labs/catamaran-assessment/v1",
        "qualification_evidence":false})
}

pub(super) fn audit() {
    let dir = scratch::directory();
    let plan = protocol(PLAN);
    let base = scratch::load(&dir, "base.json");
    let genesis = scratch::load(&dir, "genesis.json");
    assert_eq!(base["store"]["store_id"], genesis["store_id"]);
    assert_eq!(number(&base["store"], "head"), scratch::COUNT);
    assert_eq!(number(&base["store"], "events"), scratch::COUNT * 4);
    assert_eq!(
        number(&base["store"], "logical_payload_bytes"),
        scratch::BYTES
    );
    assert!(!dir.join("source").exists());
    let mut data = Vec::with_capacity(8);
    let mut traces = Vec::with_capacity(8);
    for i in 0..8 {
        let row = scratch::load(&dir, &format!("catamaran-{i}.json"));
        ledger::verify(&dir, i, &plan, &base, &row, &PANEL);
        let arm = evidence::verify(&dir, i, &plan, row, &PANEL);
        let path = dir.join(format!("catamaran-{i}"));
        traces.push(publication::verify(
            &path,
            &arm.row,
            &arm.timeline,
            arm.variant,
            arm.row["extra_switch"].as_bool().unwrap(),
        ));
        data.push(arm);
    }
    let assessment = assess(&data, &traces);
    let (info, status) =
        super::convoy::feed::audit_in(&dir, &dir.join("catamaran-2/recovered"), &data[CHECKED].row);
    assert_eq!(info.head, 27_112);
    assert_eq!(info.events, 104_224);
    assert_eq!(
        info.logical_payload_bytes,
        scratch::BYTES + model::expected_changed_bytes()
    );
    scratch::record(&dir, "catamaran-assessment.json", &assessment);
    println!("Catamaran pairs: {}", assessment["pairs"]);
    let marker = json!({
        "schema":"qoredb-labs/catamaran-scale/v1","protocol_sha256":plan,
        "synthetic":true,"hardware_timing":false,"promotion":false,
        "qualification_evidence":false,"deployment_authorized":false,
        "base_logical":scratch::BYTES,"verified_logical":info.logical_payload_bytes,
        "head":info.head,"events":info.events,"protected_arms":8,"checked_arm":CHECKED,
        "acknowledged":status.acknowledged,"pending":status.pending_through
    });
    scratch::record(&dir, "catamaran-audit.json", &marker);
    println!("\nQOREDB_CATAMARAN_SCALE {marker}");
}
