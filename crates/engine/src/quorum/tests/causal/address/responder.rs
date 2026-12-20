use super::super::intersection::{NewVotes, losing_bridge_case};
use super::LAYOUT;

#[test]
fn q69_slices_recover_all_six_responder_changes_with_one_and_both_new_votes() {
    for old in [3u8, 5, 6] {
        for new in [3u8, 5, 6].into_iter().filter(|&q| q != old) {
            for votes in [NewVotes::Bridge, NewVotes::Joiner, NewVotes::Both] {
                losing_bridge_case(old, new, LAYOUT, votes);
            }
        }
    }
}
