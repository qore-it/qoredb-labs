//! Eight-position fixture and its seeded predecessor for the stripe study.

use super::history::{Edit, Machine, Request, Select, Stored, VersionId, Write};
use std::collections::BTreeMap;

impl Machine {
    pub fn seed() -> Self {
        let mut machine = Self {
            head: 1,
            policy: 0,
            branches: BTreeMap::new(),
            outcomes: BTreeMap::new(),
        };
        let branch = machine.branches.entry(0).or_default();
        branch.versions.insert(
            "inventory/stock".into(),
            vec![Stored {
                id: VersionId {
                    sequence: 1,
                    ordinal: 0,
                },
                time: 1,
                edit: Edit::Put("available=1".into()),
            }],
        );
        branch.versions.insert(
            "payment/ledger".into(),
            vec![Stored {
                id: VersionId {
                    sequence: 1,
                    ordinal: 1,
                },
                time: 1,
                edit: Edit::Put("clear".into()),
            }],
        );
        machine
    }
}

/// Build the eight-position window and its exact request order.
pub fn main_requests(machine: &Machine) -> Vec<Request> {
    let base = machine.view(0, machine.head);
    let stock = machine.point_witness(0, machine.head, "inventory/stock", Select::Latest);
    let ledger = machine.point_witness(0, machine.head, "payment/ledger", Select::Latest);
    let shipping = machine.range_witness(0, machine.head, "shipping/", "shipping0", Select::Latest);
    let branch_one = machine.view(1, machine.head);
    vec![
        Request {
            actor: 0,
            id: 201,
            base,
            points: vec![ledger],
            ranges: vec![],
            writes: vec![
                Write {
                    key: "payment/ledger".into(),
                    time: 10,
                    edit: Edit::Put("captured".into()),
                },
                Write {
                    key: "shipping/label".into(),
                    time: 10,
                    edit: Edit::Put("label-created".into()),
                },
            ],
            unique: vec![],
        },
        Request {
            actor: 0,
            id: 202,
            base,
            points: vec![stock.clone()],
            ranges: vec![shipping],
            writes: vec![
                Write {
                    key: "order/1".into(),
                    time: 11,
                    edit: Edit::Put("new".into()),
                },
                Write {
                    key: "inventory/stock".into(),
                    time: 11,
                    edit: Edit::Put("reserved".into()),
                },
            ],
            unique: vec![],
        },
        Request {
            actor: 0,
            id: 203,
            base,
            points: vec![],
            ranges: vec![],
            writes: vec![Write {
                key: "order/1".into(),
                time: 12,
                edit: Edit::Put("new".into()),
            }],
            unique: vec![],
        },
        Request {
            actor: 0,
            id: 204,
            base,
            points: vec![],
            ranges: vec![],
            writes: vec![Write {
                key: "order/1".into(),
                time: 13,
                edit: Edit::Put("duplicate".into()),
            }],
            unique: vec!["order/1".into()],
        },
        Request {
            actor: 0,
            id: 205,
            base,
            points: vec![stock],
            ranges: vec![],
            writes: vec![],
            unique: vec![],
        },
        Request {
            actor: 0,
            id: 206,
            base,
            points: vec![],
            ranges: vec![],
            writes: vec![Write {
                key: "shipping/priority".into(),
                time: 14,
                edit: Edit::Put("hot".into()),
            }],
            unique: vec!["shipping/priority".into()],
        },
        Request {
            actor: 1,
            id: 207,
            base: branch_one,
            points: vec![],
            ranges: vec![],
            writes: vec![Write {
                key: "shipping/priority".into(),
                time: 14,
                edit: Edit::Put("sibling".into()),
            }],
            unique: vec!["shipping/priority".into()],
        },
        Request {
            actor: 0,
            id: 208,
            base,
            points: vec![],
            ranges: vec![],
            writes: vec![Write {
                key: "order/1".into(),
                time: 15,
                edit: Edit::Delete,
            }],
            unique: vec![],
        },
    ]
}
