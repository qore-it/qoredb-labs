//! Arm ledgers, selections and retained package inventory.
use super::super::{basin, fairway, scratch};
use super::{model, number};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

pub(in super::super) fn verify(
    root: &Path,
    i: usize,
    plan: &str,
    base: &Value,
    row: &Value,
    panel: &super::Panel,
) {
    let (variant, busy) = panel.order[i];
    let arm = root.join(format!("{}-{i}", panel.prefix));
    assert!(!root.join(format!("failed-{i}.json")).exists());
    assert!(!root.join("source").exists());
    assert!(!arm.join("source").exists());
    assert!(!arm.join("prefix").exists());
    let started = scratch::load(root, &format!("started-{i}.json"));
    assert_eq!(
        started,
        json!({
            "index":i,"mode":"Paced","variant":variant,"busy":busy,
            "lane":"Separate","policy":"Overlap","protocol":plan
        })
    );
    assert_eq!(row["protocol"], plan);
    assert_eq!(row["base"], base["sha256"]);
    assert_eq!(row["mode"], "Paced");
    assert_eq!(row["policy"], "Overlap");
    assert_eq!(row["lane"], "Separate");
    assert_eq!(row["variant"], variant);
    assert_eq!(number(row, "index"), i as u64);
    assert_eq!(row["busy"], busy);
    assert_eq!(row["kept_restore"], i == super::CHECKED);
    assert_eq!(row["kept_payload"], true);

    let expected_logical = scratch::BYTES + model::expected_changed_bytes();
    assert_eq!(number(row, "head"), 27_112);
    assert_eq!(number(row, "events"), 104_224);
    assert_eq!(number(row, "acked"), 27_111);
    assert_eq!(number(row, "pending"), 27_112);
    assert_eq!(number(row, "logical"), expected_logical);
    assert_eq!(number(row, "copy_bytes"), number(base, "physical_bytes"));
    assert_eq!(number(row, "replayed"), 2);
    assert!(row["scratch"].as_u64().is_some());
    let _ = number(row, "setup_us");
    assert_eq!(number(row, "generation"), 1);
    assert!(number(row, "prefix_rows") > 0);
    assert!(number(row, "suffix_rows") > 0);

    assert_eq!(number(row, "publications"), 2048);
    assert_eq!(number(row, "pairs"), 512);
    assert_eq!(number(row, "formation_us"), 32_768_000);
    assert!(number(row, "uncovered_formation_ns") <= 32_768_000 * 1000);
    let copied = number(row, "copied_forward_bytes");
    assert!(
        copied <= (2048 + 1) * fairway::MAX_SELECTION_BYTES,
        "copied_forward_bytes {copied}"
    );
    let records = number(row, "max_records");
    assert!(
        (4..=fairway::MAX_RECORDS).contains(&records),
        "max_records {records}"
    );

    let replacement = arm.join("replacement");
    let manifest = scratch::load(&replacement, "manifest.json");
    assert_eq!(
        manifest,
        json!({
            "format":"qoredb-backup","version":1,"store":base["store"],
            "file":{
                "name":"store.qdb","physical_bytes":base["physical_bytes"],
                "sha256":base["sha256"]
            }
        })
    );
    let payload = replacement.join("store.qdb");
    assert!(payload.is_file());
    assert_eq!(
        payload.metadata().unwrap().len(),
        number(base, "physical_bytes")
    );
    let recovered = arm.join("recovered");
    assert_eq!(recovered.join("store.qdb").is_file(), i == super::CHECKED);
    assert_eq!(recovered.exists(), i == super::CHECKED);
    if i == super::CHECKED {
        assert_eq!(fs::read_dir(&recovered).unwrap().count(), 1);
    }
    assert!(!arm.join("queue").exists());
    assert!(!arm.join("witness").exists());

    let twin = variant == "Twin";
    let selected = if twin {
        panel.mirrored.expect("missing mirror validator")(&arm, row)
    } else {
        basin::check_selection(&arm, row)
    };
    assert_eq!(selected["tip"]["base"], base["sha256"]);
    assert_eq!(selected["tip"]["n"], model::OFFERS);
    assert_eq!(selected["seal"]["anchor"]["base"], base["sha256"]);
    assert_eq!(selected["seal"]["anchor"]["n"], 2048);
    assert_eq!(selected["seal"]["bytes"], number(row, "seal_bytes"));
    let sealed = arm.join("sealed").join("overlay");
    assert!(sealed.is_file());
    assert_eq!(sealed.metadata().unwrap().len(), number(row, "seal_bytes"));
    let selection_bytes = number(row, "selection_bytes");
    if !twin {
        assert!(selection_bytes > 0 && selection_bytes <= 2048 * fairway::MAX_SELECTION_BYTES);
    }

    let clock = &row["clock"];
    assert_eq!(number(clock, "offers"), model::OFFERS);
    let issued = number(clock, "issued");
    let replied = number(clock, "replies");
    let applied = number(clock, "applied");
    assert_eq!(issued + number(clock, "not_issued"), model::OFFERS);
    assert_eq!(replied + number(clock, "late"), model::OFFERS);
    assert_eq!(replied + number(clock, "in_flight"), issued);
    assert_eq!(applied + number(clock, "applied_late"), model::OFFERS - 2);
    assert_eq!(number(clock, "folds"), model::OFFERS - 2);
    let debt = number(clock, "peak_debt_bound");
    assert!(debt <= 8, "debt {debt}");
    assert_eq!(number(clock, "file_syncs"), if twin { 4096 } else { 2048 });
    assert_eq!(number(clock, "dir_syncs"), if twin { 0 } else { 2048 });
    let writer =
        issued == model::OFFERS && replied == model::OFFERS && applied == model::OFFERS - 2;
    let foreground = row["foreground_met"].as_bool().unwrap();
    assert_eq!(foreground, writer);
    let overlap = number(clock, "during_transfer");
    assert_eq!(
        clock["window_met"].as_bool().unwrap(),
        writer && overlap > 8
    );
    let service_us = number(clock, "service_us");
    let phases = number(clock, "ordinary_us")
        + number(clock, "capture_encode_us")
        + number(clock, "publish_us")
        + number(clock, "residual_us");
    assert!(service_us >= phases && service_us <= phases + 3);
    let publish_us = number(clock, "publish_us");
    assert!(
        number(clock, "file_sync_us") + number(clock, "dir_sync_us") + number(clock, "readback_us")
            <= publish_us
    );
    for field in [
        "span_us",
        "scheduled_p99_us",
        "issued_p99_us",
        "max_start_delay_us",
        "apply_us",
        "transfer_us",
    ] {
        let _ = number(clock, field);
    }
    let selection_us = number(row, "selection_us");
    assert!(selection_us <= publish_us);
    let service_ns = number(row, "service_ns");
    assert_eq!(service_ns / 1000, service_us);
    let copy_start_ns = number(row, "copy_start_ns");
    let completion_ns = number(row, "completion_ns");
    assert!(completion_ns >= copy_start_ns);
    assert_eq!(
        number(clock, "transfer_us"),
        (completion_ns - copy_start_ns) / 1000
    );
    let bins = row["checkpoints"].as_array().unwrap();
    assert_eq!(bins.len(), 8);
    let mut last = [0u64, 0, 0];
    let mut first_bytes = 0;
    for (b, bin) in bins.iter().enumerate() {
        let bin = bin.as_array().unwrap();
        assert_eq!(bin.len(), 4);
        let count = model::OFFERS / 8 * (b as u64 + 1);
        assert_eq!(bin[0].as_u64().unwrap(), count);
        let unissued = bin[1].as_u64().unwrap();
        let unanswered = bin[2].as_u64().unwrap();
        let bytes = bin[3].as_u64().unwrap();
        assert!(unissued <= count && unanswered <= count);
        let current = [count - unissued, count - unanswered, bytes];
        assert!(current[1] <= current[0] && current[0] <= count);
        assert!(current.iter().zip(last).all(|(n, old)| *n >= old));
        last = current;
        if b == 0 {
            first_bytes = bytes;
        }
    }
    assert_eq!(last[0], issued);
    assert_eq!(last[1], replied);
    assert_eq!(last[2], number(row, "in_window_bytes"));
    let copy_bytes = number(row, "copy_bytes");
    assert!(last[2] <= copy_bytes);
    if completion_ns <= fairway::WINDOW_NS {
        assert_eq!(last[2], copy_bytes);
    }
    let max_callers = number(row, "max_callers");
    assert!((1..=model::OFFERS).contains(&max_callers));
    assert!(
        max_callers <= number(row, "peak_at_offer")
            && number(row, "peak_at_offer") <= model::OFFERS
    );
    assert!(bins.iter().all(|b| b[2].as_u64().unwrap() <= max_callers));
    assert!(number(row, "blocked_offers") <= model::OFFERS);
    assert_eq!(number(row, "sealed_at"), 2048);
    let switch_n = number(row, "switch_n");
    assert!(switch_n > 2048 && switch_n <= model::OFFERS);
    let switch_ns = number(row, "switch_ns");
    assert!(switch_ns >= completion_ns && switch_ns >= number(row, "seal_ns"));
    let extra_switch = row["extra_switch"].as_bool().unwrap();
    if extra_switch {
        assert_eq!(switch_n, model::OFFERS);
        assert!(number(row, "extra_switch_bytes") > 0);
    } else {
        assert_eq!(number(row, "extra_switch_bytes"), 0);
        assert!(switch_ns >= (switch_n - 1) * model::PERIOD_NS);
        assert!(switch_ns / 1000 <= number(clock, "span_us"));
    }
    let combined = fairway::combined_met(
        "Paced",
        foreground,
        first_bytes,
        completion_ns,
        switch_ns,
        switch_n,
        extra_switch,
    );
    assert_eq!(row["combined_met"].as_bool().unwrap(), combined);
    let headroom = fairway::headroom_met(combined, max_callers, service_ns);
    assert_eq!(row["headroom_met"].as_bool().unwrap(), headroom);
}
