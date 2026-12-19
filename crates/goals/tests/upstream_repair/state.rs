use crate::support::{self, control_setup, one_partial, one_receiver};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::convergence::upstream::relay::{
    PartialReceiver, RelayError, RepairAuthorization, RepairVersion, Route, TrustedManifest,
    TrustedPlan, build_partial, run_route,
};

#[test]
fn permission_late_generation_retry_and_final_manifest_controls() {
    let (f, manifest, manifest_bytes, original) = control_setup();
    let partial = one_partial(&f);

    let mut revoked = one_receiver(&f);
    revoked.accept(partial.clone()).unwrap();
    revoked.revoke();
    assert!(matches!(
        revoked.finish().unwrap_err(),
        RelayError::Revoked(_)
    ));
    assert!(matches!(
        revoked.accept(partial.clone()).unwrap_err(),
        RelayError::Revoked(_)
    ));
    assert!(matches!(
        revoked.restart(f.auth.clone()).unwrap_err(),
        RelayError::Revoked(_)
    ));
    assert_eq!(revoked.discarded_partials(), 1);

    let version = RepairVersion::new(7, 1, 42);
    assert!(
        RepairAuthorization::new(
            &f.plan,
            f.lost,
            "",
            &f.auth.block,
            &f.auth.source,
            &f.helpers,
            version,
        )
        .is_err()
    );
    let mut with_target = f.helpers.to_vec();
    with_target[0] = f.lost;
    assert!(
        RepairAuthorization::new(
            &f.plan,
            f.lost,
            &f.auth.target,
            &f.auth.block,
            &f.auth.source,
            &with_target,
            version,
        )
        .is_err()
    );
    assert!(
        TrustedPlan::from_anchored_plan(b"{}", "not-a-sha", manifest.clone(), &f.operator).is_err()
    );
    assert!(
        TrustedPlan::from_anchored_plan(
            b"{}",
            support::TOPOLOGY_PLAN_SHA256,
            manifest.clone(),
            &f.operator
        )
        .is_err()
    );

    let mut completed = one_receiver(&f);
    completed.accept(partial.clone()).unwrap();
    assert!(matches!(
        completed.accept(partial.clone()).unwrap_err(),
        RelayError::Duplicate(_)
    ));
    let target = completed.finish().unwrap();
    assert_eq!(target.rows, original);
    assert!(matches!(
        completed.accept(partial.clone()).unwrap_err(),
        RelayError::Stale(_)
    ));

    let mut aborted = one_receiver(&f);
    aborted.accept(partial.clone()).unwrap();
    aborted.abort();
    assert_eq!(aborted.staged_count(), 0);
    assert_eq!(aborted.discarded_partials(), 1);
    assert!(matches!(
        aborted.finish().unwrap_err(),
        RelayError::Aborted(_)
    ));
    assert!(matches!(
        aborted.accept(partial.clone()).unwrap_err(),
        RelayError::Aborted(_)
    ));

    for old_version in [
        RepairVersion::new(6, 1, 42),
        RepairVersion::new(7, 0, 42),
        RepairVersion::new(7, 1, 41),
    ] {
        let old_auth = RepairAuthorization::new(
            &f.plan,
            f.lost,
            &f.auth.target,
            &f.auth.block,
            &f.auth.source,
            &f.helpers,
            old_version,
        )
        .unwrap();
        let old_partial = build_partial(
            &f.plan,
            &old_auth,
            &f.source,
            &f.operator,
            Route::OneCombiner,
            0,
            0,
        )
        .unwrap();
        assert!(matches!(
            one_receiver(&f).accept(old_partial).unwrap_err(),
            RelayError::Stale(_)
        ));
    }
    let advanced_auth = RepairAuthorization::new(
        &f.plan,
        f.lost,
        &f.auth.target,
        &f.auth.block,
        &f.auth.source,
        &f.helpers,
        RepairVersion::new(7, 1, 43),
    )
    .unwrap();
    let mut late = one_receiver(&f);
    late.restart(advanced_auth).unwrap();
    assert!(matches!(
        late.accept(partial.clone()).unwrap_err(),
        RelayError::Stale(_)
    ));

    let mut retry = PartialReceiver::new(&f.plan, f.auth.clone(), Route::SplitTwo, 0).unwrap();
    let split_zero = build_partial(
        &f.plan,
        &f.auth,
        &f.source,
        &f.operator,
        Route::SplitTwo,
        0,
        0,
    )
    .unwrap();
    retry.accept(split_zero.clone()).unwrap();
    retry.abort();
    assert_eq!(retry.discarded_partials(), 1);
    assert!(matches!(
        retry.restart(f.auth.clone()),
        Err(RelayError::Stale(_))
    ));
    let mut rollback = f.auth.clone();
    rollback.attempt = 0;
    assert!(matches!(retry.restart(rollback), Err(RelayError::Stale(_))));
    let retry_auth = RepairAuthorization::new(
        &f.plan,
        f.lost,
        &f.auth.target,
        &f.auth.block,
        &f.auth.source,
        &f.helpers,
        RepairVersion::new(7, 2, 42),
    )
    .unwrap();
    retry.restart(retry_auth.clone()).unwrap();
    assert_eq!(retry.staged_count(), 0);
    let mut relabelled = split_zero.clone();
    relabelled.header.attempt = 2;
    assert!(matches!(
        retry.accept(relabelled),
        Err(RelayError::Corrupt(_))
    ));
    assert!(matches!(
        retry.accept(split_zero).unwrap_err(),
        RelayError::Stale(_)
    ));
    let fresh_zero = build_partial(
        &f.plan,
        &retry_auth,
        &f.source,
        &f.operator,
        Route::SplitTwo,
        0,
        0,
    )
    .unwrap();
    let fresh_one = build_partial(
        &f.plan,
        &retry_auth,
        &f.source,
        &f.operator,
        Route::SplitTwo,
        0,
        1,
    )
    .unwrap();
    retry.accept(fresh_zero).unwrap();
    retry.accept(fresh_one).unwrap();
    let verified = retry.finish().unwrap();
    assert_eq!(verified.rows, original);
    let (reread, meter) = run_route(
        &f.plan,
        &retry_auth,
        &f.source,
        &f.operator,
        Route::SplitTwo,
        0,
    )
    .unwrap();
    assert_eq!(reread.rows, original);
    assert_eq!(meter.donor_packets, 48);
    assert_eq!(meter.data_packets, 64);

    let mut tampered: crate::data::Manifest = serde_json::from_slice(&manifest_bytes).unwrap();
    tampered.digests[f.lost][0] = "0".repeat(64);
    let tampered_bytes = tampered.bytes();
    let tampered_manifest =
        TrustedManifest::from_anchored_bytes(&tampered_bytes, &sha256_hex(&tampered_bytes))
            .unwrap();
    let tampered_plan = TrustedPlan::from_anchored_plan(
        support::TOPOLOGY_PLAN,
        support::TOPOLOGY_PLAN_SHA256,
        tampered_manifest,
        &f.operator,
    )
    .unwrap();
    let tampered_auth = RepairAuthorization::new(
        &tampered_plan,
        f.lost,
        &f.auth.target,
        &f.auth.block,
        &f.auth.source,
        &f.helpers,
        version,
    )
    .unwrap();
    let mut tampered_receiver =
        PartialReceiver::new(&tampered_plan, tampered_auth.clone(), Route::OneCombiner, 0).unwrap();
    let tampered_partial = build_partial(
        &tampered_plan,
        &tampered_auth,
        &f.source,
        &f.operator,
        Route::OneCombiner,
        0,
        0,
    )
    .unwrap();
    tampered_receiver.accept(tampered_partial).unwrap();
    assert!(matches!(
        tampered_receiver.finish().unwrap_err(),
        RelayError::Manifest(_)
    ));
    assert!(matches!(
        run_route(
            &tampered_plan,
            &tampered_auth,
            &f.source,
            &f.operator,
            Route::OneCombiner,
            0
        )
        .unwrap_err(),
        RelayError::Manifest(_)
    ));
}
