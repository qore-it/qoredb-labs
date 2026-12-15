use super::*;

fn progress() -> Progress {
    Progress {
        store_id: StoreId([7; 16]),
        head: 32,
        options: Maintenance {
            mode: "auto".into(),
            rows: 4,
            interval_ms: 5,
        },
        text: Some(Index {
            through: 24,
            head: 32,
            versions: 24,
            postings: 24,
            complete: false,
        }),
        time: json!({"head":32,"through":32,"timed":0,"complete":true}),
        text_pending: true,
        text_transactions: 24,
        text_batches: 6,
        time_pending: false,
        time_transactions: 0,
        time_batches: 0,
        selective_scans: 3,
        selective_scan_bytes: 12000,
        decoded_bytes: 24000,
        max_batch_transactions: 4,
        max_batch_bytes: 4000,
        prepare_us: 20,
        writer_us: 200,
        max_writer_us: 50,
    }
}

#[test]
fn reports_cannot_hide_incomplete_coverage_or_unbounded_work() {
    let good = progress();
    let verify = |s: &Progress| s.validate(good.store_id, good.head, Policy::Auto, &good.options);
    verify(&good).unwrap();
    let plan = Workload {
        seed: 1,
        clients: 2,
        operations: 16,
        payload_bytes: 32,
    };
    assert!(good.verify_complete(Policy::Auto, &plan).is_err());
    for defect in [
        "pending", "time", "postings", "count", "rows", "bytes", "writer", "mode", "scans",
        "coverage",
    ] {
        let mut s = good.clone();
        match defect {
            "pending" => s.text_pending = false,
            "time" => s.time["through"] = json!(30),
            "postings" => s.text.as_mut().unwrap().postings = 0,
            "count" => s.text_batches = 5,
            "rows" => s.max_batch_transactions = 5,
            "bytes" => s.decoded_bytes += 1,
            "writer" => s.max_writer_us = 1,
            "mode" => s.options.mode = "off".into(),
            "scans" => s.selective_scans = 0,
            _ => s.text = None,
        }
        assert!(verify(&s).is_err(), "{defect}");
    }
}

#[test]
fn completed_background_prefix_can_be_followed_by_synchronous_commits() {
    let mut s = progress();
    let plan = Workload {
        seed: 1,
        clients: 2,
        operations: 16,
        payload_bytes: 32,
    };
    s.text = Some(Index {
        through: 32,
        head: 32,
        versions: 32,
        postings: 32,
        complete: true,
    });
    s.text_pending = false;
    s.validate(s.store_id, 32, Policy::Auto, &s.options)
        .unwrap();
    s.verify_complete(Policy::Auto, &plan).unwrap();
    assert!(
        s.validate(s.store_id, 32, Policy::Prebuilt, &s.options)
            .is_err()
    );
    assert!(s.validate(s.store_id, 32, Policy::Off, &s.options).is_err());
}
