use super::*;

#[test]
fn format_two_splits_keys_and_runs_bounded_maintenance_and_audit() {
    let cluster = Cluster::new();
    let mut leader = cluster.leader(1);
    let root = view(&leader, 0, 0);
    commit(
        &mut leader,
        0,
        root,
        Action::Fork { child: 1, owner: 1 },
        501,
    );
    for i in 0..8u8 {
        let branch = view(&leader, 1, 1);
        let key = if i % 2 == 0 { 10 + i } else { 200 + i };
        commit(
            &mut leader,
            1,
            branch,
            update(vec![put(key, i64::from(i), &format!("red item {i}"))]),
            502 + u64::from(i),
        );
    }
    let target = view(&leader, 1, 1);
    let dir = cluster._dir.path().join("mirror-two-format");
    let mirror = create(&dir, &leader, 1, &target, 2);
    assert_eq!(mirror.format(), 2);
    let stats = mirror.stats().unwrap();
    let head = stats["local_head"].as_u64().unwrap();
    assert!(head >= 9);
    for seq in 1..=head {
        for unit in ["unit-even", "unit-odd"] {
            let path = dir
                .join("projection")
                .join(unit)
                .join(format!("{seq:020}.part"));
            assert!(path.is_file(), "{} slot {seq} is missing", unit);
        }
    }
    assert!(stats["packs"].as_u64().unwrap() >= 1, "bounded pack window");
    assert!(stats["moves"].as_u64().unwrap() >= 1, "bounded relocation");
    assert!(stats["audited"].as_u64().unwrap() > 0, "real audit");
    let projection = dir.join("projection");
    assert!(
        std::fs::read_dir(projection.join("unit-even"))
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("pack-")),
        "a historical pack window is published"
    );
    assert!(
        std::fs::read_dir(projection.join("relocated-odd"))
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".part")),
        "a historical fragment is moved"
    );
    compare_point(&mirror, &leader, 1, &target, 10, Select::Latest);
    compare_point(&mirror, &leader, 1, &target, 211, Select::Latest);
    compare_hits(
        &mirror,
        &leader,
        1,
        &target,
        &query(Select::All, 0, 255, Some("red")),
    );
    mirror.verify(&leader).unwrap();
}

#[test]
fn corrupted_material_fails_verification_and_open() {
    let cluster = Cluster::new();
    let mut leader = cluster.leader(1);
    let root = view(&leader, 0, 0);
    commit(
        &mut leader,
        0,
        root,
        Action::Fork { child: 1, owner: 1 },
        601,
    );
    let branch = view(&leader, 1, 1);
    commit(&mut leader, 1, branch, update(vec![put(1, 10, "red")]), 602);
    let target = view(&leader, 1, 1);
    let dir = cluster._dir.path().join("mirror-corrupt");
    let mirror = create(&dir, &leader, 1, &target, 1);
    let stats = mirror.stats().unwrap();
    let head = stats["local_head"].as_u64().unwrap();
    let fragment = dir
        .join("projection")
        .join("unit-even")
        .join(format!("{head:020}.part"));
    std::fs::remove_file(&fragment).unwrap();
    assert!(mirror.verify(&leader).is_err());
    assert!(Mirror::open(&dir, &leader, 1).is_err());
}
