//! Fused publication: one lane body, a double witness and bounded replay.

use super::FusedCrash;

mod crash;
mod damage;
mod rotation;
mod route;
mod support;

#[test]
fn crash_during_body_is_unwitnessed() {
    crash::case(
        FusedCrash::DuringBody,
        "two_unit::checkpoint::fused::tests::crash_during_body_is_unwitnessed",
        false,
    );
}

#[test]
fn crash_before_witness_ignores_a_complete_body() {
    crash::case(
        FusedCrash::BeforeWitness,
        "two_unit::checkpoint::fused::tests::crash_before_witness_ignores_a_complete_body",
        false,
    );
}

#[test]
fn crash_after_first_witness_recovers_the_pair() {
    crash::case(
        FusedCrash::AfterFirstWitness,
        "two_unit::checkpoint::fused::tests::crash_after_first_witness_recovers_the_pair",
        false,
    );
}

#[test]
fn crash_after_sync_recovers_the_pair() {
    crash::case(
        FusedCrash::AfterSync,
        "two_unit::checkpoint::fused::tests::crash_after_sync_recovers_the_pair",
        false,
    );
}

#[test]
fn crash_after_sync_recovers_a_single_decision() {
    crash::case(
        FusedCrash::AfterSync,
        "two_unit::checkpoint::fused::tests::crash_after_sync_recovers_a_single_decision",
        true,
    );
}

#[test]
fn crash_before_checkpoint_keeps_the_older_root() {
    crash::case(
        FusedCrash::BeforeCheckpoint,
        "two_unit::checkpoint::fused::tests::crash_before_checkpoint_keeps_the_older_root",
        false,
    );
}

#[test]
fn crash_after_checkpoint_selects_the_newest_root() {
    crash::case(
        FusedCrash::AfterCheckpoint,
        "two_unit::checkpoint::fused::tests::crash_after_checkpoint_selects_the_newest_root",
        false,
    );
}

#[test]
fn crash_after_sync_survives_newest_checkpoint_loss() {
    crash::fallback_case(
        "two_unit::checkpoint::fused::tests::crash_after_sync_survives_newest_checkpoint_loss",
    );
}

#[test]
fn publication_matches_the_reference_on_both_routes() {
    route::publication_matches_the_reference_on_both_routes();
}

#[test]
fn two_rotations_preserve_the_pinned_cut_and_bound_a_new_pair() {
    rotation::two_rotations_preserve_the_pinned_cut_and_bound_a_new_pair();
}

#[test]
fn removing_the_newest_checkpoint_reopens_the_older_prefix() {
    rotation::removing_the_newest_checkpoint_reopens_the_older_prefix();
}

#[test]
fn missing_lane_fails_closed() {
    damage::missing_lane_fails_closed();
}

#[test]
fn truncated_final_body_refuses_before_the_acknowledged_prefix() {
    damage::truncated_final_body_refuses_before_the_acknowledged_prefix();
}

#[test]
fn corrupted_final_body_refuses_before_the_acknowledged_prefix() {
    damage::corrupted_final_body_refuses_before_the_acknowledged_prefix();
}

#[test]
fn corrupted_body_digest_refuses_before_the_acknowledged_prefix() {
    damage::corrupted_body_digest_refuses_before_the_acknowledged_prefix();
}

#[test]
fn one_zeroed_witness_copy_recovers_and_still_detects_body_loss() {
    damage::one_zeroed_witness_copy_recovers_and_still_detects_body_loss();
}
