use super::*;

fn is_token(text: &str) -> bool {
    text.bytes().all(|byte| ALPHABET.contains(&byte))
}

#[test]
fn requests_follow_the_fixed_schedule_and_names() {
    let first = request(0);
    assert_eq!(first.request_id, "mixed/0/1");
    assert_eq!(first.mutations.len(), 2);
    assert_eq!(first.mutations[0].entity, "orders/0/0033/a");
    assert_eq!(first.mutations[1].entity, "orders/0/0033/b");
    assert_eq!(first.mutations[0].event_time, Some(1_700_000_001));
    assert_eq!(first.mutations[1].event_time, Some(1_700_000_001));
    let text0 = first.mutations[0].operation.payload().unwrap();
    let text1 = first.mutations[1].operation.payload().unwrap();
    assert_eq!(text0.len(), 256);
    assert_eq!(text0.len() + text1.len(), 1000);
    let prefix0 = "ticket0r1 ticket0r1 reserved ";
    let prefix1 = "ticket0r1 ";
    assert!(text0.starts_with(prefix0));
    assert!(text1.starts_with(prefix1));
    assert!(is_token(&text0[prefix0.len()..]));
    assert!(is_token(&text1[prefix1.len()..]));
    assert_ne!(&text0[prefix0.len()..], &text1[prefix1.len()..]);

    for slot in 0..24u64 {
        let (writer, index) = shape(slot);
        let req = request(slot);
        assert_eq!(req.request_id, format!("mixed/{writer}/{index}"));
        assert_eq!(req.mutations.len(), 2);
        assert_ne!(req.mutations[0].entity, req.mutations[1].entity);
        let combined = combined_bytes(writer, index);
        assert_eq!(BYTE_SCHEDULE[((index - 1 + writer) % 8) as usize], combined);
        for (ordinal, mutation) in req.mutations.iter().enumerate() {
            let payload = mutation.operation.payload().unwrap();
            assert!(payload.is_ascii());
            assert_eq!(mutation.event_time, event_time(index));
            assert_eq!(mutation.entity, entity(writer, index, ordinal));
        }
        let first = req.mutations[0].operation.payload().unwrap();
        let second = req.mutations[1].operation.payload().unwrap();
        assert_eq!(first.len(), 256);
        assert_eq!(first.len() + second.len(), combined);
        assert!(is_token(
            &second[format!("ticket{writer}r{index} ").len()..]
        ));
    }

    let shipped = request(16);
    assert_eq!(shipped.request_id, "mixed/0/3");
    assert!(
        shipped.mutations[0]
            .operation
            .payload()
            .unwrap()
            .starts_with("ticket0r3 ticket0r3 shipped ")
    );
    let seventh = request(48);
    assert_eq!(seventh.mutations[0].event_time, Some(1_699_999_407));
    let last_schedule = request(7);
    let payload0 = last_schedule.mutations[0].operation.payload().unwrap();
    let payload1 = last_schedule.mutations[1].operation.payload().unwrap();
    assert_eq!(payload0.len() + payload1.len(), 256_000);
    assert_eq!(last_schedule.mutations[0].entity, "orders/7/0033/a");
}

#[test]
fn hot_keys_repeat_while_ordinary_keys_do_not() {
    let hot5 = request(32);
    assert_eq!(hot5.request_id, "mixed/0/5");
    assert_eq!(hot5.mutations[0].entity, "orders/0/0001/a");
    assert_eq!(hot5.mutations[1].entity, "orders/0/0001/b");

    let hot165 = request(1312);
    assert_eq!(hot165.request_id, "mixed/0/165");
    assert_eq!(hot165.mutations[0].entity, hot5.mutations[0].entity);
    assert_eq!(hot165.mutations[1].entity, hot5.mutations[1].entity);
    assert_ne!(
        hot165.mutations[0].operation.payload(),
        hot5.mutations[0].operation.payload()
    );

    let hot160 = request(1272);
    assert_eq!(hot160.mutations[0].entity, "orders/0/0000/a");

    let ordinary = request(24);
    assert_eq!(ordinary.request_id, "mixed/0/4");
    assert_eq!(ordinary.mutations[0].entity, "orders/0/0036/a");
    let ordinary166 = request(1320);
    assert_ne!(
        ordinary166.mutations[0].entity,
        ordinary.mutations[0].entity
    );
    assert_eq!(ordinary166.mutations[0].entity, "orders/0/0165/a");

    let hot7 = request(32 + 7);
    assert_eq!(hot7.request_id, "mixed/7/5");
    assert_eq!(hot7.mutations[0].entity, "orders/7/0001/a");
    assert_ne!(hot7.mutations[0].entity, hot5.mutations[0].entity);
}

fn search_page(cut: &BranchCut) -> Value {
    let n = cut.sequence;
    let id = cut.store_id;
    let req = request(0);
    let hit = |ordinal: usize, numerator: u64, denominator: u64| {
        let mutation = &req.mutations[ordinal];
        json!({
            "version": {
                "origin": "main",
                "origin_id": id,
                "predecessor_origin": null,
                "prior_live_origin": null,
                "id": {"transaction": 1, "ordinal": ordinal},
                "entity": &mutation.entity,
                "event_time": mutation.event_time,
                "predecessor": null,
                "prior_live": null,
                "operation": &mutation.operation,
            },
            "score": {"numerator": numerator, "denominator": denominator},
        })
    };
    json!({
        "cut": cut,
        "branch": "main",
        "selector": "all",
        "terms": [TERM],
        "path": "index",
        "documents": 2 * n,
        "tokens": 6 * n,
        "total_hits": 2,
        "items": [
            hit(0, 48 * n, 78 * n),
            hit(1, 24 * n, 42 * n),
        ],
        "next": null,
        "examined": n,
        "decoded_bytes": 1,
    })
}

#[test]
fn search_checks_cover_every_selector_and_negative_shape() {
    let id = StoreId([3; 16]);
    let cut = BranchCut {
        store_id: id,
        branch: "main".into(),
        branch_id: id,
        sequence: 4096,
    };
    let good = search_page(&cut);
    check_search(&good, &cut).unwrap();

    let cases: Vec<(&str, Value)> = vec![
        ("selector", {
            let mut p = good.clone();
            p["selector"] = json!("latest");
            p
        }),
        ("terms", {
            let mut p = good.clone();
            p["terms"] = json!(["other"]);
            p
        }),
        ("cut", {
            let mut p = good.clone();
            p["cut"]["sequence"] = json!(4097);
            p
        }),
        ("documents", {
            let mut p = good.clone();
            p["documents"] = json!(2 * 4096 + 1);
            p
        }),
        ("tokens", {
            let mut p = good.clone();
            p["tokens"] = json!(6 * 4096 - 1);
            p
        }),
        ("hits", {
            let mut p = good.clone();
            p["total_hits"] = json!(3);
            p
        }),
        ("next", {
            let mut p = good.clone();
            p["next"] = json!("cursor");
            p
        }),
        ("missing-hit", {
            let mut p = good.clone();
            p["items"].as_array_mut().unwrap().pop();
            p
        }),
        ("extra-hit", {
            let mut p = good.clone();
            let extra = p["items"][1].clone();
            p["items"].as_array_mut().unwrap().push(extra);
            p
        }),
        ("score", {
            let mut p = good.clone();
            p["items"][0]["score"]["denominator"] = json!(78 * 4096 + 1);
            p
        }),
        ("order", {
            let mut p = good.clone();
            p["items"].as_array_mut().unwrap().swap(0, 1);
            p
        }),
        ("entity", {
            let mut p = good.clone();
            p["items"][0]["version"]["entity"] = json!("orders/0/0033/other");
            p
        }),
        ("version-id", {
            let mut p = good.clone();
            p["items"][0]["version"]["id"]["ordinal"] = json!(1);
            p
        }),
        ("time", {
            let mut p = good.clone();
            p["items"][0]["version"]["event_time"] = json!(1_700_000_000);
            p
        }),
        ("payload", {
            let mut p = good.clone();
            p["items"][0]["version"]["operation"]["payload"] = json!("other");
            p
        }),
        ("origin", {
            let mut p = good.clone();
            p["items"][0]["version"]["origin"] = json!("fork");
            p
        }),
        ("origin-id", {
            let mut p = good.clone();
            p["items"][0]["version"]["origin_id"] = json!(StoreId([4; 16]));
            p
        }),
        ("predecessor-origin", {
            let mut p = good.clone();
            p["items"][0]["version"]["predecessor_origin"] = json!("fork");
            p
        }),
    ];
    for (name, page) in cases {
        assert!(check_search(&page, &cut).is_err(), "{name}");
    }
    let other = BranchCut {
        sequence: 4096,
        ..cut.clone()
    };
    check_search(&good, &other).unwrap();
    assert!(
        check_search(
            &good,
            &BranchCut {
                branch: "fork".into(),
                ..cut
            }
        )
        .is_err()
    );
}

fn point_fixture(slot: u64, id: StoreId, seq: u64, ordinal: usize) -> BranchVersion {
    let req = request(slot);
    let mutation = &req.mutations[ordinal];
    serde_json::from_value(json!({
        "origin": "main",
        "origin_id": id,
        "predecessor_origin": null,
        "prior_live_origin": null,
        "id": {"transaction": seq, "ordinal": ordinal},
        "entity": &mutation.entity,
        "event_time": mutation.event_time,
        "predecessor": null,
        "prior_live": null,
        "operation": &mutation.operation,
    }))
    .unwrap()
}

#[test]
fn point_checks_identity_contents_and_origin() {
    let id = StoreId([9; 16]);
    let seed = point_fixture(0, id, 1, 1);
    check_point(Some(seed.clone()), id, 1, 0, 1).unwrap();

    let reordered = point_fixture(4096, id, 5000, 0);
    check_point(Some(reordered.clone()), id, 5000, 4096, 0).unwrap();

    assert!(check_point(None, id, 1, 0, 0).is_err());
    assert!(check_point(Some(seed.clone()), id, 1, 0, 2).is_err());
    assert!(check_point(Some(seed.clone()), StoreId([8; 16]), 1, 0, 1).is_err());

    let mut bad = seed.clone();
    bad.origin = "fork".into();
    assert!(check_point(Some(bad), id, 1, 0, 1).is_err());

    let mut bad = seed.clone();
    bad.origin_id = StoreId([8; 16]);
    assert!(check_point(Some(bad), id, 1, 0, 1).is_err());

    let mut bad = seed.clone();
    bad.predecessor_origin = Some("fork".into());
    assert!(check_point(Some(bad), id, 1, 0, 1).is_err());

    let mut bad = seed.clone();
    bad.version.id.transaction = 2;
    assert!(check_point(Some(bad), id, 1, 0, 1).is_err());

    let mut bad = seed.clone();
    bad.version.id.ordinal = 0;
    assert!(check_point(Some(bad), id, 1, 0, 1).is_err());

    let mut bad = seed.clone();
    bad.version.entity.push('x');
    assert!(check_point(Some(bad), id, 1, 0, 1).is_err());

    let mut bad = seed.clone();
    bad.version.event_time = Some(1_700_000_000);
    assert!(check_point(Some(bad), id, 1, 0, 1).is_err());

    let mut bad = seed.clone();
    bad.version.operation = Operation::Put {
        payload: "wrong".into(),
    };
    assert!(check_point(Some(bad), id, 1, 0, 1).is_err());

    let mut bad = seed;
    bad.version.operation = Operation::Delete {
        reason: "removed".into(),
    };
    assert!(check_point(Some(bad), id, 1, 0, 1).is_err());
}

#[test]
fn feed_digest_rejects_malformed_history_before_hashing() {
    let seed: Vec<u64> = (0..SEED_SLOTS).collect();
    check_order(&seed).unwrap();

    let mut swapped_seed = seed.clone();
    swapped_seed.swap(0, 1);
    assert!(feed_digest(StoreId([1; 16]), &swapped_seed).is_err());
    assert!(feed_digest(StoreId([1; 16]), &seed[..4095]).is_err());

    let mut reordered = seed.clone();
    reordered.extend([4097, 4096]);
    check_order(&reordered).unwrap();

    let mut reordered3 = seed.clone();
    reordered3.extend([4096, 4098, 4097]);
    check_order(&reordered3).unwrap();

    let mut duplicate = seed.clone();
    duplicate.extend([4096, 4096]);
    assert!(feed_digest(StoreId([1; 16]), &duplicate).is_err());

    let mut out_of_order = seed.clone();
    out_of_order.extend([4104, 4096, 4097, 4098, 4099, 4100, 4101, 4102, 4103]);
    assert!(feed_digest(StoreId([1; 16]), &out_of_order).is_err());

    let mut gap = seed.clone();
    gap.extend([4096, 4104]);
    assert!(feed_digest(StoreId([1; 16]), &gap).is_err());

    let mut wrong_seed = seed.clone();
    wrong_seed.extend([4098]);
    assert!(feed_digest(StoreId([1; 16]), &wrong_seed).is_err());

    let mut too_long = seed;
    too_long.extend(4096..4096 + MAX_LIVE_SLOTS + 1);
    assert!(feed_digest(StoreId([1; 16]), &too_long).is_err());
}

#[test]
fn feed_digest_is_stable_for_the_seed_history() {
    let seed: Vec<u64> = (0..SEED_SLOTS).collect();
    let digest = feed_digest(StoreId([7; 16]), &seed).unwrap();
    assert_eq!(digest.len(), 64);
    assert!(
        digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    );
}
