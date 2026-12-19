use crate::support::{self, Fixture, control_setup, one_partial, one_receiver};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::convergence::upstream::relay::{
    OperatorMatrix, Partial, PartialReceiver, RelayError, RepairAuthorization, RepairVersion,
    Route, SourcePackets, TrustedManifest, build_partial, run_route, verify_source,
};

fn rejected_one(f: &Fixture, mutate: impl FnOnce(&mut Partial)) -> RelayError {
    let mut partial = one_partial(f);
    mutate(&mut partial);
    one_receiver(f).accept(partial).unwrap_err()
}

#[test]
fn changed_empty_reordered_missing_and_damaged_controls() {
    let (f, _manifest, manifest_bytes, _original) = control_setup();
    assert_eq!(
        sha256_hex(support::TOPOLOGY_PLAN),
        support::TOPOLOGY_PLAN_SHA256
    );

    let mutations: [fn(&mut Partial); 8] = [
        |partial| partial.header.target = "other-target".into(),
        |partial| partial.header.block = "other-block".into(),
        |partial| partial.header.source = "other-source".into(),
        |partial| partial.header.helpers.swap(4, 5),
        |partial| partial.header.target_node = 3,
        |partial| partial.header.plan_sha256 = "0".repeat(64),
        |partial| partial.header.manifest_sha256 = "0".repeat(64),
        |partial| partial.header.operator_sha256 = "0".repeat(64),
    ];
    for mutate in mutations {
        let mut partial = one_partial(&f);
        mutate(&mut partial);
        assert!(matches!(
            one_receiver(&f).accept(partial).unwrap_err(),
            RelayError::Unauthorized(_)
        ));
    }
    assert!(matches!(
        rejected_one(&f, |partial| partial.header.bytes = 4095),
        RelayError::Corrupt(_)
    ));

    let mut packets = f.source.packets().to_vec();
    packets[0][0][17] ^= 0x80;
    let damaged_source = SourcePackets::new(&f.helpers, &f.rows, packets).unwrap();
    // A leader must not inspect another group's rows.
    let build = |group| {
        build_partial(
            &f.plan,
            &f.auth,
            &damaged_source,
            &f.operator,
            Route::SplitTwo,
            0,
            group,
        )
    };
    assert!(matches!(build(0), Err(RelayError::Corrupt(_))));
    assert!(build(1).is_ok());
    assert!(matches!(
        verify_source(&f.plan, &f.auth, &damaged_source).unwrap_err(),
        RelayError::Corrupt(_)
    ));
    assert!(matches!(
        run_route(
            &f.plan,
            &f.auth,
            &damaged_source,
            &f.operator,
            Route::OneCombiner,
            0
        )
        .unwrap_err(),
        RelayError::Corrupt(_)
    ));

    assert!(SourcePackets::new(&[], &f.rows, Vec::new()).is_err());
    assert!(SourcePackets::new(&f.helpers, &[], Vec::new()).is_err());
    let header = one_partial(&f).header;
    assert!(Partial::new(header, Vec::new()).is_err());
    let mut empty_partial = one_partial(&f);
    empty_partial.rows.clear();
    assert!(matches!(
        empty_partial.verify().unwrap_err(),
        RelayError::Corrupt(_)
    ));
    assert!(matches!(
        one_receiver(&f).finish().unwrap_err(),
        RelayError::Missing(_)
    ));
    assert!(OperatorMatrix::new(Vec::new()).is_err());
    assert!(PartialReceiver::new(&f.plan, f.auth.clone(), Route::Direct, 0).is_err());
    assert!(
        build_partial(
            &f.plan,
            &f.auth,
            &f.source,
            &f.operator,
            Route::Direct,
            0,
            0,
        )
        .is_err()
    );

    let mut swapped_helpers = f.helpers;
    swapped_helpers.swap(1, 2);
    assert!(SourcePackets::new(&swapped_helpers, &f.rows, f.source.packets().to_vec()).is_err());
    let reversed_helpers: Vec<usize> = f.helpers.iter().rev().copied().collect();
    assert!(
        RepairAuthorization::new(
            &f.plan,
            f.lost,
            &f.auth.target,
            &f.auth.block,
            &f.auth.source,
            &reversed_helpers,
            RepairVersion::new(7, 1, 42),
        )
        .is_err()
    );
    let mut bad_rows = f.rows;
    bad_rows.swap(0, 1);
    assert!(SourcePackets::new(&f.helpers, &bad_rows, f.source.packets().to_vec()).is_err());
    assert!(matches!(
        rejected_one(&f, |partial| partial.header.contributors.swap(0, 1)),
        RelayError::Unauthorized(_)
    ));
    assert!(matches!(
        rejected_one(&f, |partial| partial.rows.swap(0, 1)),
        RelayError::Corrupt(_)
    ));
    let partial = one_partial(&f);
    let mut reordered = partial.rows;
    reordered.swap(0, 1);
    let rehashed = Partial::new(partial.header, reordered).unwrap();
    let mut receiver = one_receiver(&f);
    receiver.accept(rehashed).unwrap();
    assert!(matches!(
        receiver.finish().unwrap_err(),
        RelayError::Manifest(_)
    ));

    assert!(matches!(
        rejected_one(&f, |partial| partial.header.donor = f.helpers[1]),
        RelayError::Unauthorized(_)
    ));
    let mut split = PartialReceiver::new(&f.plan, f.auth.clone(), Route::SplitTwo, 0).unwrap();
    let split_part = build_partial(
        &f.plan,
        &f.auth,
        &f.source,
        &f.operator,
        Route::SplitTwo,
        0,
        0,
    )
    .unwrap();
    split.accept(split_part).unwrap();
    assert!(matches!(
        split.finish().unwrap_err(),
        RelayError::Missing(_)
    ));
    let mut missing_packets = f.source.packets().to_vec();
    missing_packets[0].pop();
    assert!(SourcePackets::new(&f.helpers, &f.rows, missing_packets).is_err());
    let mut missing_rows = one_partial(&f);
    missing_rows.rows.pop();
    assert!(missing_rows.verify().is_err());
    assert!(
        build_partial(
            &f.plan,
            &f.auth,
            &f.source,
            &f.operator,
            Route::SplitTwo,
            0,
            2,
        )
        .is_err()
    );

    assert!(matches!(
        rejected_one(&f, |partial| partial.rows[0][0] ^= 0x40),
        RelayError::Corrupt(_)
    ));
    assert!(matches!(
        TrustedManifest::from_anchored_bytes(&manifest_bytes, &sha256_hex(b"wrong-anchor"))
            .unwrap_err(),
        RelayError::Manifest(_)
    ));
    let mut coefs = f.operator.coefs().to_vec();
    coefs[0][0] = coefs[0][0].wrapping_add(1);
    let changed_operator = OperatorMatrix::new(coefs).unwrap();
    assert!(matches!(
        run_route(
            &f.plan,
            &f.auth,
            &f.source,
            &changed_operator,
            Route::OneCombiner,
            0
        )
        .unwrap_err(),
        RelayError::Operator(_)
    ));
}
