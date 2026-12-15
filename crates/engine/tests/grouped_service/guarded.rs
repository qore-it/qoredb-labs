//! Guarded decisions, branches and subscribers stay out of the commit counters.

use crate::support::*;

#[test]
fn guarded_and_branch_work_stays_out_of_commit_statistics() {
    let server = Running::start(Grouping::Bounded(4));
    let mut owner = server.client();
    let mut rival = server.client();
    let mut tx = owner.begin_transaction("guarded").unwrap();
    tx.require(Condition::Absent {
        entity: "seat".into(),
    })
    .unwrap();
    tx.write(put("seat", "owner", 1)).unwrap();
    let guarded = tx.commit().unwrap();
    assert_eq!(guarded.status, TransactionStatus::Committed);
    assert_eq!(guarded.sequence, Some(1));
    let mut tx = rival.begin_transaction("claimed").unwrap();
    tx.require(Condition::Absent {
        entity: "seat".into(),
    })
    .unwrap();
    tx.write(put("seat", "rival", 1)).unwrap();
    let conflicted = tx.commit().unwrap();
    assert_eq!(conflicted.status, TransactionStatus::Conflict);
    assert_eq!(conflicted.sequence, None);
    let mut tx = rival.begin_transaction("inspect").unwrap();
    tx.require(Condition::Head {}).unwrap();
    assert_eq!(tx.commit().unwrap().status, TransactionStatus::ReadOnly);
    assert_eq!(owner.outcome("guarded").unwrap(), Some(guarded.clone()));
    assert_eq!(owner.outcome("claimed").unwrap(), Some(conflicted));
    assert_eq!(rival.outcome("inspect").unwrap().unwrap().sequence, None);

    let main = owner.pin("main", None).unwrap();
    let fork = owner.fork("shadow", &main).unwrap();
    let branch_request = TransactionRequest {
        request_id: "guarded".into(),
        conditions: vec![],
        mutations: vec![put("seat", "branch", 2)],
    };
    let branch_base = owner.pin("shadow", None).unwrap();
    let branch = owner
        .branch_transact(&branch_base, &branch_request)
        .unwrap();
    assert_eq!(branch.branch_id, fork.branch_id);
    assert_eq!(branch.outcome.status, TransactionStatus::Committed);
    assert_eq!(
        owner.branch_outcome("shadow", "guarded").unwrap(),
        Some(branch)
    );
    assert_eq!(
        owner.outcome("guarded").unwrap(),
        Some(guarded),
        "the same ID names a separate main decision"
    );
    assert_eq!(
        point_value(&mut owner, &main, "seat", Selector::Latest).as_deref(),
        Some("owner")
    );
    let shadow = owner.pin("shadow", None).unwrap();
    assert_eq!(
        point_value(&mut owner, &shadow, "seat", Selector::Latest).as_deref(),
        Some("branch")
    );
    assert_idle(&owner.commit_stats().unwrap());
    assert_idle(&rival.commit_stats().unwrap());
    assert_eq!(owner.info().unwrap().head, 1);

    rival.subscribe("watch", 0).unwrap();
    let receipt = owner.commit(&request("plain", "note", "india", 3)).unwrap();
    assert_eq!(receipt.sequence, 2);
    let delivery = rival.poll("watch", PageLimits::default(), 0).unwrap();
    assert_eq!(delivery.through, 2);
    assert_eq!(delivery.items.last().unwrap().request_id, "plain");
    let token = delivery.token.unwrap();
    assert_eq!(rival.ack("watch", &token).unwrap().acknowledged, 2);
    let stats = owner.commit_stats().unwrap();
    assert_eq!(stats.group_size, 4);
    assert_eq!(stats.requests, 1);
    assert_eq!(stats.positions, 1);
    assert_eq!(stats.durable_commits, 1);
    assert_eq!(stats.shared_commits, 0);
    assert_eq!(stats.shared_positions, 0);
    assert_eq!(stats.replays, 0);
    assert_eq!(stats.rejected, 0);
    assert_eq!(stats.largest_group, 1);
}
