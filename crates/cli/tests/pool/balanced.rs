//! Balanced member repair: lower prior-plus-actual donor charge, placement tie
//! order, the returned donor_load carry and no unneeded donor reads.

use std::fs;

use serde_json::{Value, json};

use crate::harness::*;
use crate::repair::assert_report;
use crate::support::*;

fn member(report: &Value, index: usize) -> &Value {
    &report["members"]
        .as_array()
        .unwrap_or_else(|| panic!("report has no member array: {report}"))[index]
}

fn expected(
    seed: &SeededPool,
    target: usize,
    mut load: [u64; SLOTS],
    balanced: bool,
) -> [u64; SLOTS] {
    let mut objects: Vec<_> = slot_files(&seed.pool, target)
        .into_iter()
        .map(|name| {
            let bytes = fs::read(&name).unwrap();
            let footer = &bytes[bytes.len() - 80..];
            assert_eq!(&footer[..4], b"QPR1");
            let end = u64::from_be_bytes(footer[20..28].try_into().unwrap());
            let key = name.file_name().unwrap().to_str().unwrap();
            let pair = usize::from_str_radix(&key[..2], 16).unwrap() % 4;
            let bits = usize::from_str_radix(&key[2..4], 16).unwrap();
            let donors: Vec<_> = (0..3)
                .map(|i| (pair + i) % 4)
                .map(|p| 2 * p + ((bits >> p) & 1))
                .filter(|&i| i != target)
                .collect();
            assert_eq!(donors.len(), 2);
            (end, bytes.len() as u64, donors)
        })
        .collect();
    objects.sort_by_key(|o| o.0);
    for (_, size, choices) in objects {
        let donor = if balanced && load[choices[1]] < load[choices[0]] {
            choices[1]
        } else {
            choices[0]
        };
        load[donor] = load[donor].saturating_add(size);
    }
    load
}

#[test]
fn balanced_member_repair_charges_low_loaded_donor_and_carries_donor_load() {
    let temp = workspace();
    let seeded = seed_pool(&temp, 16);
    let target = (0..SLOTS)
        .max_by_key(|&i| slot_files(&seeded.pool, i).len())
        .unwrap();
    let plain = expected(&seeded, target, [0; SLOTS], false);
    let adjusted = expected(&seeded, target, [0; SLOTS], true);
    let copies = slot_files(&seeded.pool, target).len();
    assert!(copies >= 3);
    let slot = target.to_string();

    for copy in slot_files(&seeded.pool, target) {
        fs::remove_file(copy).expect("remove target copy");
    }
    let first = pool_cli(
        "repair-pool",
        &seeded.root,
        &seeded.pool,
        &["--member", slot.as_str(), "--ranges", "256"],
    );
    assert_report(&first);
    assert_eq!(first["member"], json!(target), "{first}");
    assert!(first.get("donor_load").is_none());
    for (index, n) in plain.into_iter().enumerate() {
        assert_eq!(member(&first, index)["read_bytes"], n);
    }

    for copy in slot_files(&seeded.pool, target) {
        fs::remove_file(copy).expect("remove target copy");
    }
    let balanced = pool_cli(
        "repair-pool",
        &seeded.root,
        &seeded.pool,
        &[
            "--member",
            slot.as_str(),
            "--donors",
            "balanced",
            "--ranges",
            "256",
        ],
    );
    assert_report(&balanced);
    assert_eq!(balanced["member"], json!(target), "{balanced}");
    let load = balanced["donor_load"]
        .as_array()
        .unwrap_or_else(|| panic!("balanced report has no donor_load: {balanced}"));
    assert_eq!(load.len(), SLOTS, "{balanced}");
    for (index, value) in load.iter().enumerate() {
        assert!(
            value.as_u64().is_some(),
            "donor_load slot {index}: {balanced}"
        );
    }
    assert_eq!(
        member(&balanced, target)["created"],
        json!(copies),
        "{balanced}"
    );
    assert_eq!(balanced["donor_load"], json!(adjusted));
    for (index, loaded) in load.iter().enumerate() {
        if index == target {
            assert_eq!(loaded, &json!(0), "target is not a donor: {balanced}");
        } else {
            assert_eq!(
                loaded,
                &member(&balanced, index)["read_bytes"],
                "zero prior load plus actual donor bytes at member {index}: {balanced}"
            );
        }
    }
    let zero_load_donors = (0..SLOTS)
        .filter(|index| *index != target)
        .filter(|index| {
            member(&balanced, *index)["read_bytes"]
                .as_u64()
                .unwrap_or(0)
                > 0
        })
        .count();
    assert!(zero_load_donors >= 1, "no donor was charged: {balanced}");

    let high = (0..SLOTS)
        .find(|&index| adjusted[index] > 0)
        .expect("an actual donor slot");
    let mut prior = [0u64; SLOTS];
    prior[high] = u64::MAX;
    let shifted = expected(&seeded, target, prior, true);
    for copy in slot_files(&seeded.pool, target) {
        fs::remove_file(copy).expect("remove target copy");
    }
    let prior_text = prior
        .iter()
        .map(u64::to_string)
        .collect::<Vec<String>>()
        .join(",");
    let carried = pool_cli(
        "repair-pool",
        &seeded.root,
        &seeded.pool,
        &[
            "--member",
            slot.as_str(),
            "--donors",
            "balanced",
            "--donor-load",
            prior_text.as_str(),
            "--ranges",
            "256",
        ],
    );
    assert_report(&carried);
    assert_eq!(carried["donor_load"], json!(shifted));
    assert_eq!(carried["member"], json!(target), "{carried}");
    assert_eq!(
        member(&carried, high)["read_bytes"],
        json!(0),
        "a saturated donor was read: {carried}"
    );
    assert_eq!(
        member(&carried, target)["created"],
        json!(copies),
        "{carried}"
    );
    let next = carried["donor_load"]
        .as_array()
        .unwrap_or_else(|| panic!("carried report has no donor_load: {carried}"));
    assert_eq!(next.len(), SLOTS, "{carried}");
    assert_eq!(
        next[target],
        json!(0),
        "the target is never carried as a donor: {carried}"
    );
    for index in 0..SLOTS {
        if index == target {
            continue;
        }
        let actual = member(&carried, index)["read_bytes"]
            .as_u64()
            .expect("member read bytes");
        assert_eq!(
            next[index],
            json!(prior[index].saturating_add(actual)),
            "donor_load must carry prior plus actual bytes at member {index}: {carried}"
        );
    }
    assert_eq!(
        next[high],
        json!(u64::MAX),
        "the unread saturated donor keeps its prior load"
    );
    assert_three_copies(&seeded.pool, seeded.external_ranges);
}
