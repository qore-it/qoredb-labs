//! Recovery and application evidence checks with independent oracle replay.

use super::evidence::{SplitError, assemble, matches_bound_record, split};
use super::history::{Cell, Machine, Select, Verdict};
use super::model::{Cluster, MAX_WINDOW, Recovery, Selection, unresolved_positions};
use super::oracle;
use super::report::fixture;
use serde_json::{Value, json};

fn recover_both(
    cluster: &Cluster,
    vote: &super::evidence::SplitVote,
    lost: Option<usize>,
    policy: u64,
    term: u64,
) -> Recovery {
    // Only the test oracle has the original proposer packet.
    let actual = cluster.recover(&vote.binding, lost, policy, term);
    let expected = oracle::recovery(cluster, vote, lost, policy, term);
    assert_eq!(actual, expected, "recovery oracle mismatch");
    actual
}

pub fn recovery() -> Value {
    let (seed, record, vote) = fixture();
    let binding = vote.binding.clone();
    let mut partial = Cluster::from_bits(&vote, 63, &seed);
    let before_head = partial.machines[0].head;
    assert!(matches!(
        oracle::application_order(&partial, &vote),
        Err(SplitError::Missing)
    ));
    assert!(matches!(partial.apply(&vote), Err(SplitError::Missing)));
    assert_eq!(partial.machines[0].head, before_head);
    let selection = partial.publish_selection(&binding).expect("selection");
    assert_eq!(selection.voters, 0b011);
    let applied = partial.apply(&vote).expect("apply");
    assert_eq!(applied, vec![0, 1]);
    assert_eq!(
        oracle::application_order(&partial, &vote).expect("application oracle"),
        applied
    );
    assert_eq!(partial.machines[0].head, 9);
    assert_eq!(
        partial.machines[0].observe(0, "order/1", Select::Latest, 9),
        Cell::Deleted {
            id: super::history::VersionId {
                sequence: 9,
                ordinal: 0,
            },
            time: 15,
        }
    );
    assert_eq!(
        partial.machines[0]
            .observe(0, "inventory/stock", Select::Latest, 9)
            .text(),
        Some("available=1")
    );
    let serve = recover_both(&partial, &vote, Some(2), 0, 1);
    assert_eq!(serve, Recovery::Serve { term: 1 });
    let readopt = recover_both(&partial, &vote, Some(0), 0, 1);
    assert_eq!(readopt, Recovery::ReAdopt { candidate: true });
    let policy = recover_both(&partial, &vote, Some(2), 1, 1);
    assert_eq!(policy, Recovery::Refuse("policy".into()));
    let stale = recover_both(&partial, &vote, Some(2), 0, 2);
    assert_eq!(stale, Recovery::Refuse("stale".into()));
    let future = recover_both(&partial, &vote, Some(2), 0, 0);
    assert_eq!(future, Recovery::Refuse("future".into()));

    let cyclic = Cluster::from_bits(&vote, 371, &seed);
    assert_eq!(cyclic.complete_sites(&binding), 0);
    assert_eq!(cyclic.committed_union(&vote).expect("contents"), record);
    let mut cyclic_clone = cyclic.clone();
    assert!(matches!(
        cyclic_clone.apply(&vote),
        Err(SplitError::Missing)
    ));
    assert_eq!(cyclic_clone.machines[0].head, 1);
    let cyclic_recovery = recover_both(&cyclic, &vote, Some(0), 0, 1);
    assert_eq!(cyclic_recovery, Recovery::ReAdopt { candidate: true });
    let missing_stripe = super::study::set_bits(3, &[(0, 0), (0, 1), (1, 0), (2, 2)]);
    let incomplete = Cluster::from_bits(&vote, missing_stripe, &seed);
    assert!(matches!(
        incomplete.survivor_union(&vote, Some(0)),
        Err(SplitError::Missing)
    ));
    assert_eq!(
        recover_both(&incomplete, &vote, Some(0), 0, 1),
        Recovery::Refuse("incomplete".into())
    );

    let mut one_site = Cluster::from_bits(
        &vote,
        super::study::set_bits(3, &[(0, 0), (0, 1), (0, 2), (1, 0)]),
        &seed,
    );
    assert!(matches!(
        one_site.publish_selection(&binding),
        Err(SplitError::Missing)
    ));
    assert_eq!(one_site.complete_sites(&binding).count_ones(), 1);
    assert_eq!(
        recover_both(&one_site, &vote, Some(2), 0, 1),
        Recovery::ReAdopt { candidate: true }
    );

    let mut rival_record = record.clone();
    rival_record.term = 9;
    let rival_vote = split(&rival_record, 11, 3).expect("rival");
    let mut rival = partial.clone();
    rival.sites[2].fragments = rival_vote.fragments.iter().cloned().map(Some).collect();
    assert_eq!(
        recover_both(&rival, &vote, Some(0), 0, 1),
        Recovery::Refuse("rival".into())
    );
    assert_eq!(
        recover_both(&rival, &vote, Some(2), 0, 1),
        Recovery::Serve { term: 1 }
    );

    let poison_selection = Selection {
        binding: rival_vote.binding.clone(),
        voters: 0b100,
        applied: 0b100,
        term: 99,
    };
    let mut lost_poison = partial.clone();
    lost_poison.sites[2].fragments = rival_vote.fragments.iter().cloned().map(Some).collect();
    lost_poison.sites[2].selection = Some(poison_selection);
    lost_poison.sites[2].applied = Some(rival_vote.record.clone());
    assert_eq!(
        recover_both(&lost_poison, &vote, Some(2), 0, 1),
        Recovery::Serve { term: 1 }
    );
    let mut lost_complete = partial.clone();
    lost_complete.sites[1] = lost_poison.sites[2].clone();
    assert_eq!(
        recover_both(&lost_complete, &vote, Some(1), 0, 1),
        Recovery::ReAdopt { candidate: true }
    );

    let mut changed = partial.clone();
    changed.sites[0].applied.as_mut().unwrap().entries[0]
        .decision
        .verdict = Verdict::Conflict;
    assert_eq!(
        recover_both(&changed, &vote, None, 0, 1),
        Recovery::Refuse("application".into())
    );
    assert!(!matches_bound_record(
        changed.sites[0].applied.as_ref().unwrap(),
        &binding,
    ));
    let mut wrong_parent = partial.clone();
    wrong_parent.sites[0].applied.as_mut().unwrap().parent = 0;
    assert_eq!(
        recover_both(&wrong_parent, &vote, None, 0, 1),
        Recovery::Refuse("application".into())
    );
    let mut wrong_term = partial.clone();
    wrong_term.sites[0].applied.as_mut().unwrap().term = 2;
    assert_eq!(
        recover_both(&wrong_term, &vote, None, 0, 1),
        Recovery::Refuse("application".into())
    );

    let mut bad_mask = partial.clone();
    bad_mask.sites[0].selection.as_mut().unwrap().voters = 0b100;
    assert_eq!(
        recover_both(&bad_mask, &vote, None, 0, 1),
        Recovery::Refuse("selection".into())
    );
    let mut bad_mask_claim = partial.clone();
    bad_mask_claim.sites[0].selection.as_mut().unwrap().applied = 0b111;
    assert_eq!(
        recover_both(&bad_mask_claim, &vote, None, 0, 1),
        Recovery::Refuse("selection".into())
    );
    let mut bad_sel_term = partial.clone();
    bad_sel_term.sites[0].selection.as_mut().unwrap().term = 2;
    assert_eq!(
        recover_both(&bad_sel_term, &vote, None, 0, 1),
        Recovery::Refuse("selection".into())
    );
    let mut bad_sel_parent = partial.clone();
    bad_sel_parent.sites[0]
        .selection
        .as_mut()
        .unwrap()
        .binding
        .parent = 0;
    assert_eq!(
        recover_both(&bad_sel_parent, &vote, None, 0, 1),
        Recovery::Refuse("selection".into())
    );
    let mut bad_applied_mask = partial.clone();
    bad_applied_mask.sites[0]
        .selection
        .as_mut()
        .unwrap()
        .applied = 0;
    assert_eq!(
        recover_both(&bad_applied_mask, &vote, None, 0, 1),
        Recovery::Refuse("application".into())
    );

    let mut interrupted = Cluster::from_bits(&vote, 63, &seed);
    let _ = interrupted.publish_selection(&binding).expect("selection");
    let slots = interrupted.sites[0]
        .fragments
        .iter()
        .map(Option::as_ref)
        .collect::<Vec<_>>();
    let first_record = assemble(&slots, &binding).expect("site record");
    interrupted.sites[0].applied = Some(first_record);
    interrupted.sites[0].selection.as_mut().unwrap().applied = 1 << 0;
    assert_eq!(
        recover_both(&interrupted, &vote, None, 0, 1),
        Recovery::ReAdopt { candidate: true }
    );
    let mut false_application_mask = interrupted.clone();
    false_application_mask.sites[1]
        .selection
        .as_mut()
        .unwrap()
        .applied = 1 << 1;
    assert_eq!(
        recover_both(&false_application_mask, &vote, None, 0, 1),
        Recovery::Refuse("application".into())
    );
    let mut missing_selection = partial.clone();
    missing_selection.sites[1].selection = None;
    missing_selection.sites[1].applied = None;
    assert!(matches!(
        missing_selection.apply(&vote),
        Err(SplitError::Missing)
    ));
    assert!(matches!(
        oracle::application_order(&missing_selection, &vote),
        Err(SplitError::Missing)
    ));

    let mut missing_parent = Machine::seed();
    missing_parent.apply_record(&record).expect("first apply");
    assert_eq!(
        missing_parent.apply_record(&record),
        Err(super::history::Error::Stale)
    );
    assert_eq!(unresolved_positions(0, 8), Ok(8));
    assert_eq!(unresolved_positions(1, 7), Ok(8));
    assert_eq!(unresolved_positions(1, 8), Err(SplitError::Limit));
    assert_eq!(MAX_WINDOW, 8);
    let partial_read = partial.recover(&vote.binding, Some(0), 0, 1) == Recovery::Serve { term: 1 };
    assert!(!partial_read);

    json!({
        "scenarios": {
            "two_complete_applied": {"lost_absent_site": "serve", "lost_complete_site": "readopt"},
            "fragment_quorum_no_full_site": {
                "committed_union_sufficient_for_contents": true,
                "complete_voters": 0,
                "application": "refused",
                "recovery": "readopt",
                "false_absence": false
            },
            "single_complete_site": {"prior_ack_assumed": false, "recovery": "readopt"},
            "rival_complete_site": {"survives": "refuse_rival", "lost": "serve"},
            "lost_state_not_inspected": {"poison_lost_absent": "serve", "poison_lost_complete": "readopt"},
            "wrong_applied_record": {"changed_contents": "refuse_application", "wrong_parent": "refuse_application", "wrong_term": "refuse_application"},
            "wrong_selection": {"voters_mask": "refuse_selection", "applied_outside_voters": "refuse_selection", "term": "refuse_selection", "parent": "refuse_selection", "missing_applied_bit": "refuse_application"},
            "pre_application_interruption": {"one_site_applied": "readopt", "false_other_mask": "refuse_application"},
            "policy_change": "refuse_policy",
            "term": {"stale": "refuse_stale", "future": "refuse_future"},
            "incomplete_pieces": "refuse_incomplete",
            "missing_parent": "refuse_stale",
            "unresolved": {"zero_plus_eight": 8, "one_plus_seven": 8, "one_plus_eight": "refused_nine"}
        },
        "oracle_matches": true,
        "selection_voters": selection.voters,
        "applied_sites": applied,
        "read_gated_after_refusal": "unavailable_not_absent"
    })
}
