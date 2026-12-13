use super::*;

#[test]
fn fixture_aborts_the_stale_empty_range_and_keeps_eight_positions() {
    for workload in Workload::ALL {
        let root = expected(workload);
        assert_eq!(root.feed.len(), 8);
        assert_eq!(root.through, 8);
        assert_eq!(root.feed[2].status, "aborted");
        assert_eq!(root.feed[2].detail, "abort:stale-empty-range");
        assert_eq!(root.feed[3].detail, "read:hot=10");
    }
}

#[test]
fn program_and_left_have_equal_logical_results() {
    let program = expected(Workload::Program);
    let left = expected(Workload::Left);
    assert_eq!(program.feed, left.feed);
    assert_eq!(program.state_sha256(), left.state_sha256());
    assert_eq!(program.feed_sha256(), left.feed_sha256());
}

#[test]
fn left_and_right_share_the_protected_prefix_and_differ_after_the_choice() {
    let left = expected(Workload::Left);
    let right = expected(Workload::Right);
    assert_eq!(left.feed[..4], right.feed[..4]);
    assert_eq!(left.snapshots[&4], right.snapshots[&4]);
    assert_ne!(left.snapshots[&6], right.snapshots[&6]);
    assert_eq!(left.feed[4].detail, "add:hot=17");
    assert_eq!(right.feed[4].detail, "add:hot=23");
    assert_ne!(left.feed[5].detail, right.feed[5].detail);
    assert_eq!(
        left.feed[5..]
            .iter()
            .map(|entry| entry.status.clone())
            .collect::<Vec<_>>(),
        right.feed[5..]
            .iter()
            .map(|entry| entry.status.clone())
            .collect::<Vec<_>>()
    );
}

#[test]
fn authentication_distinguishes_authorized_and_unknown_submitters() {
    let good = server_tail().remove(0);
    let client = client_tail(7).remove(0);
    let unknown = unknown_tail().remove(0);
    assert!(authorized(&good, &[SERVER_KEY, CLIENT_KEY]));
    assert!(authorized(&client, &[SERVER_KEY, CLIENT_KEY]));
    assert!(!authorized(&unknown, &[SERVER_KEY, CLIENT_KEY]));
    assert!(!authorized(&good, &[CLIENT_KEY]));
    assert!(!authorized(
        &server_tail().remove(0),
        &["qoredb-prefix/other/020"]
    ));
}

#[test]
fn a_tampered_intent_loses_authorization() {
    let mut intent = client_tail(7).remove(0);
    intent.op = Op::Add {
        key: "hot".to_string(),
        delta: 99,
    };
    assert!(!authorized(&intent, &[SERVER_KEY, CLIENT_KEY]));
}

#[test]
fn current_policy_protects_past_replies_and_id_is_not_an_intent() {
    let root = expected(Workload::Left);
    let old = common().remove(1);
    assert!(protected_prefix().retry(&old).is_ok());
    assert_eq!(
        root.retry(&old),
        Err("current policy forbids historical reply")
    );
    assert!(root.retry(&client_tail(7)[0]).is_ok());
    assert_eq!(root.retry(&client_tail(13)[0]), Err("retry mismatch"));
    assert_eq!(root.retry(&server_tail()[0]), Err("retry mismatch"));
}

#[test]
fn grouped_waves_reproduce_the_layout_independent_feed() {
    let intents = intents(Workload::Left);
    let mut root = Root::base();
    root.commit(&intents[0..2]);
    root.commit(&intents[2..4]);
    root.commit(&intents[4..6]);
    root.commit(&intents[6..8]);
    assert_eq!(root.feed, expected(Workload::Left).feed);
}
