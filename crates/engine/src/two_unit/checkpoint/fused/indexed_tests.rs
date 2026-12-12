//! Indexed checkpoint prototype: unchanged catalog pages are shared across
//! signed generation packs, and a rotation copies only changed pages.

use super::FusedCrash;

mod crash;
mod damage;
mod rotation;
mod support;
mod work;

#[test]
fn crash_before_indexed_checkpoint_keeps_the_older_generation() {
    crash::case(
        FusedCrash::BeforeCheckpoint,
        "two_unit::checkpoint::fused::indexed_tests::crash_before_indexed_checkpoint_keeps_the_older_generation",
    );
}

#[test]
fn crash_after_indexed_checkpoint_selects_the_newer_generation() {
    crash::case(
        FusedCrash::AfterCheckpoint,
        "two_unit::checkpoint::fused::indexed_tests::crash_after_indexed_checkpoint_selects_the_newer_generation",
    );
}

#[test]
fn indexed_rotations_retain_shared_generation_files() {
    rotation::rotations_retain_shared_generations();
}

#[test]
fn indexed_replay_cap_refuses_a_new_pair_at_the_bound() {
    rotation::cap_refuses_a_new_pair_at_the_replay_bound();
}

#[test]
fn removing_a_required_old_generation_refuses_instead_of_zero_filling() {
    damage::removing_a_required_old_generation_refuses();
}

#[test]
fn corrupting_a_required_old_page_refuses_instead_of_zero_filling() {
    damage::corrupting_a_required_old_page_refuses();
}

#[test]
fn damaged_selected_header_never_serves_a_hole() {
    damage::damaged_selected_header_never_serves_a_hole();
}

#[test]
fn flat_creation_and_open_keep_the_legacy_image() {
    damage::flat_stores_keep_the_legacy_image();
}

#[test]
fn indexed_checkpoint_work() {
    work::run();
}
