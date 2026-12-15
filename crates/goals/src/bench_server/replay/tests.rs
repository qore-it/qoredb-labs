use super::*;
use serde_json::json;

fn ack(seq: u64) -> Ack {
    Ack {
        sequence: seq,
        client: 0,
        op: seq as usize - 1,
        request_id: format!("r{seq}"),
        entity: format!("e{seq}"),
        payload: format!("value{seq}"),
    }
}
fn cut() -> BranchCut {
    BranchCut {
        store_id: StoreId([1; 16]),
        branch_id: StoreId([1; 16]),
        branch: "main".into(),
        sequence: 3,
    }
}
fn page(start: u64, end: u64) -> BranchPage {
    let store = cut().store_id;
    let items=(start..=end).map(|n|{
        let a=ack(n);
        json!({"sequence":n,"store_id":store,"origin":"main","origin_id":store,"order":{"main":n,"serial":0},"request_id":a.request_id,
            "events":[{"id":{"transaction":n,"ordinal":0},"entity":a.entity,"origin":"main","origin_id":store,"predecessor":null,"prior_live":null,
                "predecessor_origin":null,"prior_live_origin":null,"event_time":null,"operation":{"kind":"put","payload":a.payload}}]})
    }).collect::<Vec<_>>();
    serde_json::from_value(json!({"items":items,"cut":cut(),"decoded_bytes":2000,"examined":3,"next":(end<3).then_some(end)})).unwrap()
}
fn ledger() -> Ledger {
    expected_from_acks(&[ack(1), ack(2), ack(3)]).unwrap()
}

#[test]
fn every_acked_position_is_required_once_in_client_order() {
    assert!(expected_from_acks(&[ack(1), ack(3)]).is_err());
    assert!(expected_from_acks(&[ack(1), ack(1)]).is_err());
    assert!(
        expected_from_acks(&[Ack {
            sequence: 0,
            ..ack(1)
        }])
        .is_err()
    );
    assert!(expected_from_acks(&[ack(1), Ack { op: 2, ..ack(2) }]).is_err());
    assert!(
        expected_from_acks(&[
            ack(1),
            Ack {
                request_id: "r1".into(),
                ..ack(2)
            }
        ])
        .is_err()
    );
}

#[test]
fn complete_replay_and_live_window_match_the_same_ledger() {
    let expected = ledger();
    let mut verifier = Verifier::new(cut(), &expected, "feed.replay").unwrap();
    verifier.apply(&page(1, 2)).unwrap();
    verifier.apply(&page(3, 3)).unwrap();
    assert!(verifier.apply(&page(3, 3)).is_err());
    verifier.finish().unwrap();
    let live = check_live_page(&page(2, 3), &cut(), 1).unwrap();
    assert_eq!(live.len(), 2);
    for row in live {
        row.verify(&expected, "feed.live").unwrap();
    }
}

#[test]
fn changed_commit_or_payload_is_not_an_acked_history() {
    let expected = ledger();
    for defect in ["request", "entity", "bytes"] {
        let mut p = page(1, 3);
        let tx = &mut p.items[1];
        match defect {
            "request" => tx.request_id = "foreign".into(),
            "entity" => tx.events[0].version.entity = "other".into(),
            _ => {
                tx.events[0].version.operation = Operation::Put {
                    payload: "different".into(),
                }
            }
        }
        assert!(
            Verifier::new(cut(), &expected, "feed.replay")
                .unwrap()
                .apply(&p)
                .is_err()
        );
        assert!(
            check_live_page(&p, &cut(), 0).unwrap()[1]
                .verify(&expected, "feed.live")
                .is_err()
        );
    }
}

#[test]
fn bad_metadata_and_incomplete_or_duplicate_windows_are_refused() {
    for defect in [
        "cut", "cursor", "empty", "initial", "gap", "foreign", "order", "ordinal", "time",
        "restore", "work",
    ] {
        let mut p = page(1, 3);
        match defect {
            "cut" => p.cut.sequence += 1,
            "cursor" => p.next = Some(2),
            "empty" => p.items.clear(),
            "initial" => p.items[0].sequence = 0,
            "gap" => p.items[1].sequence = 3,
            "foreign" => p.items[0].events[0].origin_id = StoreId([2; 16]),
            "order" => p.items[1].order.serial = 1,
            "ordinal" => p.items[1].events[0].version.id.ordinal = 1,
            "time" => p.items[1].events[0].version.event_time = Some(1),
            "restore" => {
                p.items[0].events[0].version.operation = Operation::Restore {
                    payload: "value1".into(),
                }
            }
            _ => p.examined = 2,
        }
        assert!(check_live_page(&p, &cut(), 0).is_err(), "{defect}");
        assert!(
            Verifier::new(cut(), &ledger(), "feed.replay")
                .unwrap()
                .apply(&p)
                .is_err(),
            "{defect}"
        );
    }
}

#[test]
fn partial_pages_must_resume_at_the_last_position() {
    let expected = ledger();
    let mut verifier = Verifier::new(cut(), &expected, "feed.replay").unwrap();
    let mut broken = page(1, 2);
    broken.next = Some(1);
    assert!(verifier.apply(&broken).is_err());
    verifier.apply(&page(1, 2)).unwrap();
    assert!(verifier.finish().is_err());
    assert!(check_live_page(&page(1, 2), &cut(), 0).is_err());
}
