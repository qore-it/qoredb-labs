use super::*;

#[test]
fn open_replays_three_windows_per_cohort_and_links_previous_versions() {
    let s = series([5; 16], Shape::Open).unwrap();
    assert_eq!(s.rows.len(), COHORTS * 3 * 8);
    assert_eq!(s.feeds.len(), COHORTS * 3);
    assert!(is_sha256(&s.head));
    assert!(
        s.rows
            .iter()
            .all(|(_, d)| d["verdict"] == json!("Committed"))
    );
    assert_eq!(s.rows[0].0["id"], json!(100));
    assert_eq!(s.rows[8].0["id"], json!(108));
    assert_eq!(s.rows[24].0["id"], json!(124));
    assert_eq!(s.rows[0].0["base"]["cut"]["through"], json!(0));
    assert_eq!(s.rows[8].0["base"]["cut"]["through"], json!(0));
    assert_eq!(s.rows[24].0["base"]["cut"]["through"], json!(24));
    assert_eq!(s.rows[0].0["writes"][0]["time"], json!(10));
    assert_eq!(s.rows[24].0["writes"][0]["time"], json!(17));
    assert_eq!(s.rows[0].1["receipt"]["sequence"], json!(1));
    assert_eq!(s.rows[0].1["receipt"]["events"], json!(4));
    assert_eq!(s.rows[0].1["receipt"]["store_id"], json!(vec![5; 16]));

    let retries: Vec<Value> = s.rows.iter().map(|(_, d)| d.clone()).collect();
    assert_eq!(s.retries_sha256, digest_of(&json!(retries)).unwrap());
    assert_eq!(s.source_sha256, digest_of(&json!(&s.rows)).unwrap());

    let deliveries = |base_row: usize, first_pos: u64, previous: &[Option<u64>]| {
        s.rows[base_row..base_row + 8]
            .iter()
            .enumerate()
            .map(|(j, (input, _))| {
                let changes: Vec<Value> = input["writes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .enumerate()
                    .map(|(ordinal, w)| {
                        let previous = previous[j].map_or(
                            Value::Null,
                            |transaction| json!({"transaction": transaction, "ordinal": ordinal}),
                        );
                        json!({
                            "key": w["key"],
                            "id": {"transaction": first_pos + j as u64, "ordinal": ordinal},
                            "previous": previous,
                            "time": w["time"],
                            "edit": w["edit"]
                        })
                    })
                    .collect();
                json!({
                    "branch": 0,
                    "position": first_pos + j as u64,
                    "request": input["id"],
                    "changes": changes
                })
            })
            .collect::<Vec<_>>()
    };
    let first = deliveries(0, 1, &[None; 8]);
    assert_eq!(s.feeds[0], digest_of(&json!(first)).unwrap());
    let previous: Vec<_> = (1..=8).map(Some).collect();
    let second_cohort = deliveries(24, 25, &previous);
    assert_eq!(s.feeds[3], digest_of(&json!(second_cohort)).unwrap());
}

#[test]
fn guarded_replays_conflicts_exists_and_read_only_controls() {
    let s = series([5; 16], Shape::Guarded).unwrap();
    assert_eq!(s.rows.len(), COHORTS * 3 * 8);
    assert_eq!(s.feeds.len(), COHORTS * 3);
    for c in 0..COHORTS {
        let base = 24 * c;
        for j in 0..8 {
            assert_eq!(s.rows[base + j].1["verdict"], json!("Committed"));
        }
        for g in 1..3 {
            let start = base + 8 * g;
            assert_eq!(s.rows[start].1["verdict"], json!("Conflict"));
            assert_eq!(s.rows[start + 1].1["verdict"], json!("Exists"));
            assert_eq!(s.rows[start + 2].1["verdict"], json!("ReadOnly"));
            for j in 3..8 {
                assert_eq!(s.rows[start + j].1["verdict"], json!("Committed"));
            }
            assert_eq!(s.rows[start].1["receipt"]["events"], json!(0));
            assert_eq!(s.rows[start].0["spans"], json!([[0, 2]]));
            assert_eq!(s.rows[start].0["reads"][0]["key"], json!(0));
            assert_eq!(s.rows[start].0["reads"][1]["key"], json!(1));
            assert_eq!(s.rows[start + 1].0["unique"], json!([2]));
            assert_eq!(s.rows[start + 1].0["writes"].as_array().unwrap().len(), 1);
            assert_eq!(s.rows[start + 1].0["writes"][0]["key"], json!(2));
            assert_eq!(s.rows[start + 2].0["reads"][0]["key"], json!(0));
            assert_eq!(
                s.rows[start + 2].0["reads"][0]["select"],
                json!({"Effective":1})
            );
            assert_eq!(s.rows[start + 2].0["reads"][0]["seen"], Value::Null);
        }
    }
    assert_eq!(s.rows[8].0["reads"][0]["seen"], Value::Null);
    assert_eq!(s.rows[32].0["reads"][0]["seen"][0]["transaction"], json!(1));
    assert_eq!(
        s.rows[56].0["reads"][0]["seen"][0]["transaction"],
        json!(25)
    );
}

#[test]
fn reply_starts_each_window_after_the_previous_ack_and_copies_text() {
    let s = series([5; 16], Shape::Reply).unwrap();
    assert_eq!(s.rows.len(), COHORTS * 3 * 8);
    assert_eq!(s.feeds.len(), COHORTS * 3);
    assert!(
        s.rows
            .iter()
            .all(|(_, d)| d["verdict"] == json!("Committed"))
    );
    for c in 0..COHORTS {
        let base = 24 * c;
        assert_eq!(s.rows[base].0["base"]["cut"]["through"], json!(base as u64));
        assert_eq!(
            s.rows[base + 8].0["base"]["cut"]["through"],
            json!((base + 8) as u64)
        );
        assert_eq!(
            s.rows[base + 16].0["base"]["cut"]["through"],
            json!((base + 16) as u64)
        );
        let first = &s.rows[base].0["writes"][0]["edit"]["Put"];
        let copied1 = &s.rows[base + 8].0["writes"][0]["edit"]["Put"];
        let copied2 = &s.rows[base + 16].0["writes"][0]["edit"]["Put"];
        assert_eq!(&s.rows[base + 8].0["reads"][0]["key"], &json!(0));
        assert_eq!(&s.rows[base + 8].0["reads"][0]["select"], &json!("Latest"));
        assert_eq!(
            s.rows[base + 8].0["reads"][0]["seen"][0]["transaction"],
            json!((base + 1) as u64)
        );
        assert_eq!(copied1, first);
        assert_eq!(&s.rows[base + 16].0["reads"][0]["key"], &json!(16));
        assert_eq!(copied2, copied1);
        assert_eq!(&s.rows[base + 8].0["writes"][0]["key"], &json!(16));
        assert_eq!(&s.rows[base + 16].0["writes"][0]["key"], &json!(32));
    }
}

#[test]
fn abandon_replays_one_window_per_cohort() {
    let s = series([5; 16], Shape::Abandon).unwrap();
    assert_eq!(s.rows.len(), COHORTS * 8);
    assert_eq!(s.feeds.len(), COHORTS);
    assert!(
        s.rows
            .iter()
            .all(|(_, d)| d["verdict"] == json!("Committed"))
    );
    assert_eq!(s.rows[7].1["receipt"]["sequence"], json!(8));
    assert_eq!(s.rows[8].0["id"], json!(124));
    assert_eq!(s.rows[8].0["base"]["cut"]["through"], json!(8));
    assert_eq!(s.rows[8].0["writes"][0]["time"], json!(17));
    assert_eq!(s.rows[511].1["receipt"]["sequence"], json!(512));
}

#[test]
fn effective_selects_greatest_eligible_time_then_position() {
    let mut versions = Versions::new();
    let make = |transaction, ordinal, previous, time, text: &str| Stored {
        key: 1,
        id: Version {
            transaction,
            ordinal,
        },
        previous,
        time,
        edit: json!({"Put": text}),
    };
    let v1 = Version {
        transaction: 1,
        ordinal: 0,
    };
    let v2 = Version {
        transaction: 2,
        ordinal: 0,
    };
    let v3 = Version {
        transaction: 3,
        ordinal: 0,
    };
    versions.insert(
        1,
        vec![
            make(1, 0, None, 14, "a"),
            make(2, 0, Some(v1), 10, "b"),
            make(3, 0, Some(v2), 14, "c"),
        ],
    );
    let effective = json!({"Effective":14});
    let selected = select_doc(&versions, 1, &effective, 3).unwrap();
    assert_eq!(selected.id.transaction, v3.transaction);
    let earlier = select_doc(&versions, 1, &effective, 2).unwrap();
    assert_eq!(earlier.id.transaction, v1.transaction);
    assert!(select_doc(&versions, 1, &json!({"Effective":1}), 3).is_none());
    let latest = select_doc(&versions, 1, &json!("Latest"), 2).unwrap();
    assert_eq!(latest.id.transaction, v2.transaction);
    assert_eq!(
        select_doc(&versions, 1, &json!("Latest"), 3)
            .unwrap()
            .previous,
        Some(v2)
    );
}
