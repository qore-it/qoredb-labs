use super::*;
use serde_json::json;

fn digest(seed: u8) -> [u8; 32] {
    [seed; 32]
}

#[test]
fn page_and_group_bounds_are_the_documented_ones() {
    assert!(page(PAGE_DEFAULT) && page(1) && page(PAGE_MAX));
    assert!(!page(0) && !page(PAGE_MAX + 1));
    assert_eq!((MEMBERS, GROUPS, ROLES), (8, 4, 4));
    assert_eq!(PIECE_MAX, OBJECT_MAX.div_ceil(2));
}

#[test]
fn any_two_pieces_rebuild_the_object_for_every_pair() {
    for len in 1..=17usize {
        let object: Vec<u8> = (0..len)
            .map(|i| (i as u8).wrapping_mul(37) ^ 0x5a)
            .collect();
        let encoded = encode(&object);
        assert_eq!(encoded[0].len(), piece(len as u64) as usize);
        for a in 0..ROLES {
            for b in a + 1..ROLES {
                let (even, odd) =
                    pair(a, &encoded[a as usize], b, &encoded[b as usize]).expect("distinct roles");
                let rebuilt: Vec<u8> = even
                    .iter()
                    .zip(&odd)
                    .flat_map(|(even, odd)| [*even, *odd])
                    .take(len)
                    .collect();
                assert_eq!(rebuilt, object, "len {len} roles {a},{b}");
            }
        }
        assert!(pair(0, &encoded[0], 0, &encoded[0]).is_none());
        assert!(pair(3, &encoded[3], 4, &encoded[3]).is_none());
    }
    let encoded = encode(b"abcdef");
    assert!(pair(0, &encoded[0], 1, &encoded[1][..2]).is_none());
    assert_eq!(xtime(0x80), 0x1d);
    for byte in 0u8..=255 {
        assert_eq!(unxtime(xtime(byte)), byte);
        assert_eq!(multiply(byte, 0x01), byte);
        let inverse = inverse(byte);
        assert_eq!(inverse.is_some(), byte != 0);
        if let Some(inverse) = inverse {
            assert_eq!(multiply(byte, inverse), 1);
        }
    }
    assert_eq!(unxtime(1), 0x8e);
}

#[test]
fn every_role_of_one_digest_keeps_its_own_group_and_slot() {
    for seed in [0u8, 1, 2, 3, 7, 255] {
        let digest = digest(seed);
        let mut groups = Vec::new();
        let mut slots = Vec::new();
        for role in 0..ROLES {
            let group = group(&digest, role);
            let slot = role_slot(&digest, role);
            assert_eq!(slot / 2, group, "digest {seed} role {role}");
            assert_eq!(
                slot % 2,
                (digest[1] >> group) & 1,
                "digest {seed} role {role}"
            );
            groups.push(group);
            slots.push(slot);
        }
        groups.sort_unstable();
        slots.sort_unstable();
        assert_eq!(groups, [0, 1, 2, 3], "digest {seed}");
        assert!(
            slots.windows(2).all(|pair| pair[0] < pair[1]),
            "digest {seed}"
        );
        assert!(slots.iter().all(|slot| *slot < 8), "digest {seed}");
    }
    assert_eq!(piece(0), 0);
    assert_eq!(piece(1), 1);
    assert_eq!(piece(2), 1);
    assert_eq!(piece(3), 2);
    assert_eq!(span(0, 1), Some((0, 1)));
    assert_eq!(span(1, 2), Some((0, 1)));
    assert_eq!(span(2, 4), Some((1, 2)));
    assert_eq!(span(4, 4), None);
}

fn status_body() -> serde_json::Value {
    json!({
        "store_id":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15],
        "head":12,"external_through":12,"external_ranges":4,"external_bytes":10240,
        "enabled":true,"available_mask":255,"shards":4,
        "shard_reads":3,"missing":0,"invalid_lengths":0,
        "pair_checks":3,"pair_rejections":2,"verified_reads":1,
        "read_bytes":3000,"slot_read_bytes":[1000,0,0,1000,1000,0,0,0],
        "created":16,"reused":0,"written_bytes":20000,"readback_bytes":20000
    })
}

#[test]
fn coded_status_accounts_pairs_spans_and_copy_charges_exactly() {
    let status = Status::parse(status_body()).expect("valid status");
    status.whole().expect("complete pool");
    status
        .bound([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15])
        .expect("same store");
    assert!(status.bound([9; 16]).is_err());
    for (name, value) in [
        ("shards", json!(0)),
        ("shards", json!(3)),
        ("available_mask", json!(102)),
        ("enabled", json!(false)),
        ("shard_reads", json!(2)),
        ("verified_reads", json!(0)),
        ("verified_reads", json!(2)),
        ("created", json!(48)),
        ("pair_checks", json!(2)),
        ("pair_rejections", json!(3)),
        ("invalid_lengths", json!(u64::MAX)),
        ("read_bytes", json!(4000)),
        ("slot_read_bytes", json!([4000, 0, 0, 0, 0, 0, 0, 0])),
        ("external_through", json!(13)),
        ("external_ranges", json!(0)),
        ("external_bytes", json!(0)),
        ("created", json!(0)),
        ("written_bytes", json!(0)),
        ("readback_bytes", json!(19999)),
        ("reused", json!(u64::MAX)),
    ] {
        let mut forged = status_body();
        forged[name] = value.clone();
        assert!(Status::parse(forged).is_err(), "{name}={value}");
    }
    let mut disabled = status_body();
    disabled["enabled"] = json!(false);
    disabled["shards"] = json!(0);
    disabled["available_mask"] = json!(0);
    for key in [
        "shard_reads",
        "pair_checks",
        "pair_rejections",
        "verified_reads",
        "read_bytes",
        "created",
        "written_bytes",
        "readback_bytes",
    ] {
        disabled[key] = json!(0);
    }
    disabled["slot_read_bytes"] = json!([0, 0, 0, 0, 0, 0, 0, 0]);
    Status::parse(disabled.clone()).expect("disabled control");
    disabled["shard_reads"] = json!(1);
    assert!(Status::parse(disabled).is_err());
}

fn member(checked: u64, read_bytes: u64) -> serde_json::Value {
    json!({"checked":checked,"missing":0,"damaged":0,"created":0,"repaired":0,
        "read_bytes":read_bytes,"written_bytes":0,"readback_bytes":0})
}

fn repair_body() -> serde_json::Value {
    let mut members = vec![member(0, 0); 8];
    members[5] = json!({"checked":1,"missing":1,"damaged":0,"created":1,"repaired":0,
        "read_bytes":0,"written_bytes":3000,"readback_bytes":3000});
    members[6] = member(1, 3000);
    members[0] = member(1, 3000);
    json!({
        "store_id":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15],
        "head":12,"external_through":12,"external_ranges":4,"external_bytes":10240,
        "after":0,"through":3,"next":3,"group":2,"withhold":1,"scanned_ranges":1,
        "shard_bytes":3000,"source_read_bytes":0,"pair_checks":1,"pair_rejections":0,
        "members":members
    })
}

#[test]
fn selective_coded_repair_reads_two_donors_and_rewrites_only_the_target() {
    Repair::parse(repair_body()).expect("valid target page");
    for (name, value) in [
        ("group", json!(4)),
        ("withhold", json!(4)),
        ("withhold", json!(2)),
        ("group", json!(null)),
        ("through", json!(0)),
        ("scanned_ranges", json!(0)),
        ("scanned_ranges", json!(257)),
        ("shard_bytes", json!(0)),
        ("shard_bytes", json!(2)),
        ("source_read_bytes", json!(6000)),
        ("next", json!(null)),
        ("pair_checks", json!(0)),
        ("pair_rejections", json!(2)),
        ("external_ranges", json!(0)),
    ] {
        let mut forged = repair_body();
        forged[name] = value.clone();
        assert!(Repair::parse(forged).is_err(), "{name}={value}");
    }
    let mut forged = repair_body();
    forged["members"][6]["read_bytes"] = json!(u64::MAX);
    assert!(Repair::parse(forged).is_err());
    let mut forged = repair_body();
    forged["members"][5]["created"] = json!(0);
    assert!(Repair::parse(forged).is_err());
    for slot in [2, 4, 7] {
        let mut forged = repair_body();
        forged["members"].as_array_mut().unwrap().swap(0, slot);
        assert!(Repair::parse(forged).is_err());
    }

    let mut full = repair_body();
    full["group"] = json!(null);
    full["withhold"] = json!(null);
    for slot in 0..8 {
        full["members"][slot] = if slot % 2 == 0 {
            member(1, 3000)
        } else {
            member(0, 0)
        };
    }
    let page = Repair::parse(full).expect("full scrub");
    assert_eq!(page.read_bytes_total(), 12000);
    assert_eq!(page.created_total(), 0);
}

#[test]
fn the_recorded_shape_passes_and_each_counter_is_required() {
    let observation = fixture();
    validate(true, Some(observation)).expect("valid observation");
    assert!(validate(true, None).is_err());
    validate(false, None).expect("a failed run needs no evidence");
    for key in [
        "seed_created",
        "seed_source_bytes",
        "seed_pairs",
        "placement_created",
        "placement_exact",
        "placement_siblings",
        "read_shards",
        "read_pair_checks",
        "loss_cases",
        "loss_reads",
        "loss_missing",
        "loss_bytes",
        "loss_refused_cases",
        "failover_reads",
        "failover_rejections",
        "failover_bytes",
        "invalid_lengths",
        "exhaustion_refusals",
        "repair_created",
        "repair_read_bytes",
        "repair_pairs",
        "repair_scrub_written",
        "repair_source_written",
        "backup_answers",
        "switch_answers",
        "answers_checks",
    ] {
        let mut forged = serde_json::to_value(observation).expect("json");
        forged[key] = json!(u64::MAX);
        assert!(
            validate(true, Some(serde_json::from_value(forged).expect("shape"))).is_err(),
            "{key}"
        );
    }
    let mut forged = observation;
    forged.loss_survivors.swap(0, 1);
    assert!(validate(true, Some(forged)).is_err());
    let mut forged = observation;
    forged.repair_withhold = forged.repair_group;
    assert!(validate(true, Some(forged)).is_err());
    let mut forged = observation;
    forged.shard_bytes[1] = piece(forged.range_bytes[1]) + 1;
    assert!(validate(true, Some(forged)).is_err());
    for i in 0..4 {
        let mut forged = observation;
        forged.shard_bytes[i] = u64::MAX;
        assert!(validate(true, Some(forged)).is_err());
    }
    let mut forged = observation;
    forged.external_ranges = u64::MAX;
    assert!(validate(true, Some(forged)).is_err());
    let mut forged = observation;
    forged.read_slot_bytes = [u64::MAX; 8];
    assert!(validate(true, Some(forged)).is_err());
}
