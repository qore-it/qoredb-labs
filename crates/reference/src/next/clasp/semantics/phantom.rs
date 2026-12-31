use super::super::Mode;
use super::{create, normal, put, request};
use crate::next::Submission;
use qoredb::{Condition, Conflict, TransactionStatus};
use serde_json::{Value, json};
use std::path::Path;

pub(super) fn case_phantom_dependency(path: &Path, mode: Mode) -> Value {
    let mut db = create(path, mode);
    let base0 = db.pin("main", None).unwrap();
    let batch = db
        .transact_batch(&[
            Submission {
                base: base0.clone(),
                request: request("batch/earlier", vec![], vec![put("range/a", "a")]),
            },
            Submission {
                base: base0.clone(),
                request: request(
                    "batch/phantom",
                    vec![Condition::Range {
                        start: "range/".into(),
                        end: "range0".into(),
                    }],
                    vec![put("other/x", "x")],
                ),
            },
        ])
        .unwrap();
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0].position, 1);
    assert_eq!(batch[0].outcome.status, TransactionStatus::Committed);
    assert_eq!(
        (batch[0].outcome.base, batch[0].outcome.checked_through),
        (Some(0), 0)
    );
    assert_eq!(batch[0].outcome.sequence, Some(1));
    assert_eq!(batch[1].position, 2);
    assert_eq!(batch[1].outcome.status, TransactionStatus::Conflict);
    assert_eq!(
        (batch[1].outcome.base, batch[1].outcome.checked_through),
        (Some(0), 1)
    );
    assert_eq!(batch[1].outcome.sequence, None);
    assert_eq!(
        batch[1].outcome.conflict,
        Some(Conflict::Condition { index: 0 })
    );
    assert!(batch[1].events.is_empty());
    let main1 = db.pin("main", None).unwrap();
    assert_eq!(main1.sequence, 1);
    assert!(db.get(&main1, "other/x").unwrap().is_none());

    let payment = db
        .transact(
            &base0,
            &request(
                "pay/label",
                vec![],
                vec![put("shipping/1", "label"), put("ledger/1", "charge")],
            ),
        )
        .unwrap();
    assert_eq!((payment.position, payment.outcome.sequence), (3, Some(2)));
    assert_eq!(
        (payment.outcome.base, payment.outcome.checked_through),
        (Some(0), 1)
    );

    let guarded = db
        .transact(
            &base0,
            &request(
                "checkout/guarded",
                vec![Condition::Empty {
                    start: "shipping/".into(),
                    end: "shipping0".into(),
                }],
                vec![put("checkout/guarded", "g")],
            ),
        )
        .unwrap();
    assert_eq!(guarded.position, 4);
    assert_eq!(guarded.outcome.status, TransactionStatus::Conflict);
    assert_eq!(
        (guarded.outcome.base, guarded.outcome.checked_through),
        (Some(0), 2)
    );
    assert_eq!(
        guarded.outcome.conflict,
        Some(Conflict::Condition { index: 0 })
    );
    assert!(guarded.events.is_empty());

    let unguarded = db
        .transact(
            &base0,
            &request(
                "checkout/unguarded",
                vec![],
                vec![put("checkout/unguarded", "u")],
            ),
        )
        .unwrap();
    assert_eq!(unguarded.position, 5);
    assert_eq!(unguarded.outcome.status, TransactionStatus::Committed);
    assert_eq!(
        (unguarded.outcome.base, unguarded.outcome.checked_through),
        (Some(0), 2)
    );
    assert_eq!(unguarded.outcome.sequence, Some(3));
    assert_eq!(unguarded.events[0].predecessor, None);

    let current = db.pin("main", None).unwrap();
    assert!(db.get(&current, "checkout/guarded").unwrap().is_none());
    assert_eq!(
        db.get(&current, "checkout/unguarded")
            .unwrap()
            .unwrap()
            .operation
            .payload(),
        Some("u")
    );
    assert_eq!(
        db.get(&current, "shipping/1")
            .unwrap()
            .unwrap()
            .operation
            .payload(),
        Some("label")
    );

    json!({
        "decisions": [
            normal(&batch[0]),
            normal(&batch[1]),
            normal(&payment),
            normal(&guarded),
            normal(&unguarded),
        ]
    })
}
