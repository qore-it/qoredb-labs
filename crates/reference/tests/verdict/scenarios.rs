use qoredb::{Condition, Mutation, Operation, VersionId};

use super::model::{BatchCase, Tx};

fn put(entity: &str, payload: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(1),
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

fn delete(entity: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(1),
        operation: Operation::Delete {
            reason: "removed".into(),
        },
    }
}

fn restore(entity: &str, payload: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(1),
        operation: Operation::Restore {
            payload: payload.into(),
        },
    }
}

fn inv_version() -> VersionId {
    VersionId {
        transaction: 1,
        ordinal: 0,
    }
}

fn tombstone_version() -> VersionId {
    VersionId {
        transaction: 2,
        ordinal: 0,
    }
}

pub fn enterprise_case() -> BatchCase {
    let setup = vec![
        vec![
            put("inv/a-item", "stock"),
            put("pay/a-ledger", "clear"),
            put("ship/a-dock", "old"),
        ],
        vec![delete("ship/a-dock")],
    ];
    let batch = vec![
        Tx::new(
            "enterprise/precheck",
            vec![
                Condition::Head {},
                Condition::Unchanged {
                    entity: "inv/a-item".into(),
                },
                Condition::Version {
                    entity: "inv/a-item".into(),
                    version: inv_version(),
                },
                Condition::Absent {
                    entity: "never/key".into(),
                },
                Condition::Range {
                    start: "inv/".into(),
                    end: "inv0".into(),
                },
                Condition::Empty {
                    start: "ship/".into(),
                    end: "ship0".into(),
                },
            ],
            vec![],
        ),
        Tx::new(
            "enterprise/checkout",
            vec![
                Condition::Unchanged {
                    entity: "inv/a-item".into(),
                },
                Condition::Empty {
                    start: "ship/".into(),
                    end: "ship0".into(),
                },
            ],
            vec![
                put("order/1", "checkout"),
                put("inv/a-item", "reserved"),
                put("pay/order-1", "charge"),
            ],
        ),
        Tx::new(
            "enterprise/existing-absent",
            vec![Condition::Absent {
                entity: "inv/a-item".into(),
            }],
            vec![put("leak/absent", "no")],
        ),
        Tx::new(
            "enterprise/unchanged-conflict",
            vec![Condition::Unchanged {
                entity: "inv/a-item".into(),
            }],
            vec![put("leak/unchanged", "no")],
        ),
        Tx::new(
            "enterprise/stale-version",
            vec![Condition::Version {
                entity: "inv/a-item".into(),
                version: inv_version(),
            }],
            vec![put("leak/version", "no")],
        ),
        Tx::new(
            "enterprise/ship-readonly",
            vec![
                Condition::Absent {
                    entity: "never/key".into(),
                },
                Condition::Range {
                    start: "ship/".into(),
                    end: "ship0".into(),
                },
                Condition::Empty {
                    start: "ship/".into(),
                    end: "ship0".into(),
                },
            ],
            vec![],
        ),
        Tx::new(
            "enterprise/ship-pack",
            vec![
                Condition::Version {
                    entity: "ship/a-dock".into(),
                    version: tombstone_version(),
                },
                Condition::Empty {
                    start: "ship/".into(),
                    end: "ship0".into(),
                },
            ],
            vec![restore("ship/a-dock", "packed")],
        ),
        Tx::new(
            "enterprise/ship-empty-conflict",
            vec![
                Condition::Empty {
                    start: "ship/".into(),
                    end: "ship0".into(),
                },
                Condition::Absent {
                    entity: "never/key".into(),
                },
            ],
            vec![],
        ),
        Tx::new(
            "enterprise/pay-capture",
            vec![Condition::Unchanged {
                entity: "pay/a-ledger".into(),
            }],
            vec![
                put("pay/a-ledger", "captured"),
                put("pay/order-1", "captured"),
            ],
        ),
        Tx::new(
            "enterprise/conflict-order",
            vec![
                Condition::Empty {
                    start: "ship/".into(),
                    end: "ship0".into(),
                },
                Condition::Unchanged {
                    entity: "pay/a-ledger".into(),
                },
            ],
            vec![put("pay/a-ledger", "leak"), put("pay/order-1", "leak")],
        ),
        Tx::new(
            "enterprise/close",
            vec![
                Condition::Unchanged {
                    entity: "pay/a-ledger".into(),
                },
                Condition::Absent {
                    entity: "never/key".into(),
                },
            ],
            vec![put("order/2", "closed"), delete("pay/a-ledger")],
        ),
        Tx::new("enterprise/head-conflict", vec![Condition::Head {}], vec![]),
    ];
    BatchCase {
        setup,
        base: None,
        batch,
        fallback: false,
    }
}

pub fn stale_case() -> BatchCase {
    let setup = vec![
        vec![
            put("inv/a-item", "stock"),
            put("pay/a-ledger", "clear"),
            put("ship/a-dock", "old"),
        ],
        vec![delete("ship/a-dock")],
        vec![put("inv/c-stale", "late")],
        vec![put("pay/c-stale", "late")],
    ];
    let batch = vec![
        Tx::new(
            "stale/fresh-point",
            vec![
                Condition::Unchanged {
                    entity: "inv/a-item".into(),
                },
                Condition::Version {
                    entity: "inv/a-item".into(),
                    version: inv_version(),
                },
                Condition::Absent {
                    entity: "never/key".into(),
                },
            ],
            vec![put("order/stale-1", "ok")],
        ),
        Tx::new(
            "stale/range",
            vec![Condition::Range {
                start: "inv/".into(),
                end: "inv0".into(),
            }],
            vec![put("order/stale-2", "no")],
        ),
        Tx::new(
            "stale/empty",
            vec![Condition::Empty {
                start: "pay/".into(),
                end: "pay0".into(),
            }],
            vec![put("order/stale-3", "no")],
        ),
        Tx::new("stale/head", vec![Condition::Head {}], vec![]),
        Tx::new(
            "stale/unchanged",
            vec![Condition::Unchanged {
                entity: "inv/c-stale".into(),
            }],
            vec![put("order/stale-4", "no")],
        ),
        Tx::new(
            "stale/fresh-range",
            vec![
                Condition::Range {
                    start: "ship/".into(),
                    end: "ship0".into(),
                },
                Condition::Empty {
                    start: "ship/".into(),
                    end: "ship0".into(),
                },
            ],
            vec![put("order/stale-5", "ok")],
        ),
        Tx::new(
            "stale/readonly",
            vec![
                Condition::Absent {
                    entity: "never/key".into(),
                },
                Condition::Version {
                    entity: "ship/a-dock".into(),
                    version: tombstone_version(),
                },
            ],
            vec![],
        ),
    ];
    BatchCase {
        setup,
        base: Some(2),
        batch,
        fallback: false,
    }
}

pub fn four_permutations() -> Vec<[usize; 4]> {
    let mut out = Vec::new();
    for a in 0..4 {
        for b in 0..4 {
            if b == a {
                continue;
            }
            for c in 0..4 {
                if c == a || c == b {
                    continue;
                }
                out.push([a, b, c, 6 - a - b - c]);
            }
        }
    }
    assert_eq!(out.len(), 24);
    out
}

pub fn four_case(order: &[usize; 4]) -> BatchCase {
    let setup = vec![vec![
        put("inventory/item", "available"),
        put("payment/ledger", "clear"),
    ]];
    let templates = [
        Tx::new(
            "four/checkout",
            vec![
                Condition::Unchanged {
                    entity: "inventory/item".into(),
                },
                Condition::Empty {
                    start: "shipping/".into(),
                    end: "shipping0".into(),
                },
            ],
            vec![put("order/1", "new"), put("inventory/item", "reserved")],
        ),
        Tx::new(
            "four/payment",
            vec![Condition::Unchanged {
                entity: "payment/ledger".into(),
            }],
            vec![
                put("payment/ledger", "captured"),
                put("shipping/label", "label-created"),
            ],
        ),
        Tx::new(
            "four/inventory",
            vec![Condition::Version {
                entity: "inventory/item".into(),
                version: inv_version(),
            }],
            vec![put("inventory/item", "held"), delete("payment/ledger")],
        ),
        Tx::new(
            "four/inspect",
            vec![
                Condition::Range {
                    start: "inventory/".into(),
                    end: "inventory0".into(),
                },
                Condition::Empty {
                    start: "shipping/".into(),
                    end: "shipping0".into(),
                },
            ],
            vec![],
        ),
    ];
    BatchCase {
        setup,
        base: None,
        batch: order
            .iter()
            .map(|&index| templates[index].clone())
            .collect(),
        fallback: false,
    }
}

pub fn wide_case() -> BatchCase {
    let mut sources: Vec<Vec<Mutation>> = vec![Vec::new(); 7];
    for mask in 0u32..128 {
        for (bit, source) in sources.iter_mut().enumerate() {
            if mask & (1u32 << bit) != 0 {
                let key = format!("b{mask:03}-w{bit}");
                source.push(put(&key, "v"));
            }
        }
    }
    assert!(sources.iter().all(|mutations| mutations.len() == 64));
    let mut batch = Vec::new();
    for (bit, mutations) in sources.into_iter().enumerate() {
        batch.push(Tx::new(format!("wide/source-{bit}"), vec![], mutations));
    }
    for index in 7..32 {
        batch.push(Tx::new(
            format!("wide/filler-l{index}"),
            vec![Condition::Absent {
                entity: "never/key".into(),
            }],
            vec![],
        ));
    }
    let all_masks: Vec<Condition> = (0u32..128)
        .map(|mask| Condition::Range {
            start: format!("b{mask:03}-"),
            end: format!("b{mask:03}."),
        })
        .collect();
    batch.push(Tx::new("wide/target-pairs", all_masks, vec![]));
    for bit in 1..7u32 {
        let mask = 1u32 << bit;
        batch.push(Tx::new(
            format!("wide/paired-{bit}"),
            vec![Condition::Range {
                start: format!("b{mask:03}-"),
                end: format!("b{mask:03}."),
            }],
            vec![],
        ));
    }
    for index in 39..64 {
        batch.push(Tx::new(
            format!("wide/filler-r{index}"),
            vec![Condition::Absent {
                entity: "never/key".into(),
            }],
            vec![],
        ));
    }
    assert_eq!(batch.len(), 64);
    BatchCase {
        setup: vec![],
        base: Some(0),
        batch,
        fallback: true,
    }
}

pub fn retry_case() -> BatchCase {
    let setup = vec![vec![put("guard", "v1"), put("target", "v0")]];
    let batch = vec![
        Tx::new(
            "retry/advance",
            vec![Condition::Unchanged {
                entity: "guard".into(),
            }],
            vec![put("guard", "v2")],
        ),
        Tx::new(
            "retry/consumer",
            vec![Condition::Unchanged {
                entity: "guard".into(),
            }],
            vec![put("target", "new")],
        ),
        Tx::new("retry/reader", vec![Condition::Head {}], vec![]),
    ];
    BatchCase {
        setup,
        base: None,
        batch,
        fallback: false,
    }
}
