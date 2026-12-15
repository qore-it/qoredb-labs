//! The test oracle copies parent histories. It never reads the engine's indexes.
use qoredb::{
    BranchCut, BranchVersion, CommitRequest, Mutation, Operation, RangeKind, RangeQuery,
    RangeSelector, Selector, Store, StoreId, StoreOptions, TransactionRequest, TransactionStatus,
    Version, VersionId,
};
use std::collections::BTreeMap;

#[derive(Clone)]
struct History {
    owner: StoreId,
    head: u64,
    rows: Vec<BranchVersion>,
}

pub struct Scenario {
    pub db: Store,
    histories: BTreeMap<&'static str, History>,
    _dir: tempfile::TempDir,
}

impl Scenario {
    fn fork(&mut self, name: &'static str, parent: &str, at: u64) {
        let pin = self.pin(parent, at);
        let origin = self.db.fork(name, &pin).unwrap().branch_id;
        let mut copy = self.histories[parent].clone();
        copy.owner = origin;
        copy.rows.retain(|v| v.version.id.transaction <= at);
        copy.head = at;
        self.histories.insert(name, copy);
    }

    pub fn pin(&self, branch: &str, at: u64) -> BranchCut {
        let expected = BranchCut {
            store_id: self.histories["main"].owner,
            branch: branch.into(),
            branch_id: self.histories[branch].owner,
            sequence: at,
        };
        assert_eq!(self.db.branch_pin(branch, Some(at)).unwrap(), expected);
        expected
    }

    pub fn write(&mut self, branch: &str, mutations: Vec<Mutation>) {
        let history = self.histories.get_mut(branch).unwrap();
        let transaction = history.head + 1;
        let request_id = format!("edit/{transaction}");
        if branch == "main" {
            let receipt = self
                .db
                .commit(&CommitRequest {
                    request_id,
                    mutations: mutations.clone(),
                })
                .unwrap();
            assert_eq!(receipt.sequence, transaction);
        } else {
            let base = self.db.branch_pin(branch, None).unwrap();
            let request = TransactionRequest {
                request_id,
                conditions: vec![],
                mutations: mutations.clone(),
            };
            let receipt = self.db.branch_transact(&base, &request).unwrap().outcome;
            assert_eq!(receipt.status, TransactionStatus::Committed);
            assert_eq!(receipt.sequence, Some(transaction));
        }
        history.head = transaction;
        for (i, m) in mutations.into_iter().enumerate() {
            let prior = history
                .rows
                .iter()
                .rev()
                .filter(|v| v.version.entity == m.entity);
            let predecessor = prior.clone().next();
            let live = if m.operation.is_deleted() {
                prior
                    .into_iter()
                    .find(|v| !v.version.operation.is_deleted())
            } else {
                None
            };
            history.rows.push(BranchVersion {
                origin: branch.into(),
                origin_id: history.owner,
                predecessor_origin: predecessor.map(|p| p.origin.clone()),
                prior_live_origin: live.map(|p| p.origin.clone()),
                version: Version {
                    id: VersionId {
                        transaction,
                        ordinal: i as u16,
                    },
                    entity: m.entity,
                    event_time: m.event_time,
                    operation: m.operation,
                    predecessor: predecessor.map(|p| p.version.id),
                    prior_live: live.map(|p| p.version.id),
                },
            });
        }
    }

    pub fn expected(&self, cut: &BranchCut, q: &RangeQuery) -> Vec<BranchVersion> {
        let mut keys = BTreeMap::<&str, Vec<&BranchVersion>>::new();
        for row in &self.histories[cut.branch.as_str()].rows {
            let v = &row.version;
            let k = v.entity.as_str();
            if v.id.transaction <= cut.sequence
                && q.start.as_deref().is_none_or(|s| k >= s)
                && q.end.as_deref().is_none_or(|s| k < s)
                && q.prefix.as_ref().is_none_or(|s| k.starts_with(s))
            {
                keys.entry(k).or_default().push(row);
            }
        }
        let mut expected = Vec::new();
        for mut chain in keys.into_values() {
            match q.selector {
                RangeSelector::One(sel) => {
                    let pick = match sel {
                        Selector::Latest => chain.pop(),
                        Selector::Oldest => chain.first().copied(),
                        Selector::Exact(id) => chain.into_iter().find(|v| v.version.id == id),
                        Selector::EventTime(t) => chain
                            .into_iter()
                            .filter(|v| v.version.event_time.is_some_and(|x| x <= t))
                            .max_by_key(|v| (v.version.event_time, v.version.id.transaction)),
                    };
                    chain = pick.into_iter().collect();
                }
                RangeSelector::All => {}
                RangeSelector::RecordedChanges { start, end } => {
                    chain.retain(|v| (start..end).contains(&v.version.id.transaction))
                }
                RangeSelector::EventChanges { start, end } => {
                    chain.retain(|v| {
                        v.version
                            .event_time
                            .is_some_and(|t| (start..end).contains(&t))
                    });
                    chain.sort_by_key(|v| (v.version.event_time, v.version.id.transaction));
                }
            }
            expected.extend(
                chain
                    .into_iter()
                    .filter(|v| matches_filter(q, &v.version.operation))
                    .cloned(),
            );
        }
        expected
    }
}

fn matches_filter(q: &RangeQuery, op: &Operation) -> bool {
    let default = if matches!(q.selector, RangeSelector::One(_)) {
        RangeKind::Live
    } else {
        RangeKind::Any
    };
    let include = match q.kind.unwrap_or(default) {
        RangeKind::Any => true,
        RangeKind::Live => !op.is_deleted(),
        RangeKind::Delete => op.is_deleted(),
        RangeKind::Put => matches!(op, Operation::Put { .. }),
        RangeKind::Restore => matches!(op, Operation::Restore { .. }),
    };
    include
        && q.contains
            .as_ref()
            .is_none_or(|s| op.payload().is_some_and(|p| p.contains(s)))
}

pub fn put(key: &str, event_time: Option<i64>, text: &str) -> Mutation {
    Mutation {
        entity: key.into(),
        event_time,
        operation: Operation::Put {
            payload: text.into(),
        },
    }
}

fn delete(key: &str, time: Option<i64>) -> Mutation {
    Mutation {
        operation: Operation::Delete {
            reason: "removed".into(),
        },
        ..put(key, time, "")
    }
}

pub fn sample() -> Scenario {
    let dir = tempfile::tempdir().unwrap();
    let db = Store::create(dir.path().join("db"), StoreOptions::default()).unwrap();
    let main = History {
        owner: db.info().unwrap().store_id,
        head: 0,
        rows: vec![],
    };
    let mut s = Scenario {
        db,
        histories: BTreeMap::from([("main", main)]),
        _dir: dir,
    };
    s.write(
        "main",
        vec![put("a", Some(10), "alpha"), put("b", None, "beta")],
    );
    s.write("main", vec![put("c", Some(5), "gamma")]);
    s.write("main", vec![put("a", Some(10), "alpha2")]);
    s.write("main", vec![delete("b", Some(3))]);
    s.write(
        "main",
        vec![Mutation {
            operation: Operation::Restore {
                payload: "beta2".into(),
            },
            ..put("b", Some(20), "")
        }],
    );
    s.write("main", vec![put("d", None, "delta")]);
    s.fork("left", "main", 6);
    s.fork("right", "main", 6);
    s.write("left", vec![put("a", Some(10), "left-a")]);
    s.write("left", vec![delete("c", None)]);
    s.fork("leaf", "left", 8);
    s.write(
        "leaf",
        vec![put("a", Some(11), "leaf-a"), put("b", Some(21), "leaf-b")],
    );
    s.write(
        "main",
        vec![put("a", Some(7), "alpha3"), put("e", Some(10), "echo")],
    );
    s.write(
        "main",
        vec![put("c", Some(10), "gamma2"), delete("f", Some(10))],
    );
    s.write("main", vec![put("g", Some(-5), "negative")]);
    s.write("main", vec![put("h", Some(10), "tie-h")]);
    s.write("right", vec![put("a", Some(12), "right-a")]);
    s.write("right", vec![put("b", Some(9), "right-b")]);
    s.write("main", vec![put("i", Some(10), "iota")]);
    s.write("left", vec![put("j", Some(12), "left-j")]);
    s
}
