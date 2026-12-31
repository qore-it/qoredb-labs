use qoredb::{
    BranchCut, Condition, Cut, Error as QoreError, Mutation, Operation, PageLimits, Store, StoreId,
    StoreOptions, TransactionOutcome, TransactionRequest, TransactionStatus, Version,
};
use qoredb_reference::next::{Decision, Engine, Error, IndexLayout, Layout, Pin};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

#[derive(Clone)]
pub(super) struct Recorded {
    pub branch: String,
    pub id: String,
    pub base: u64,
    pub request: TransactionRequest,
    pub expected: TransactionOutcome,
    pub decision: Decision,
    pub events: Option<Vec<Version>>,
}

pub(super) struct Harness {
    pub control: Store,
    pub engine: Engine,
    pub control_store: StoreId,
    pub engine_store: StoreId,
    pub control_root: PathBuf,
    pub engine_root: PathBuf,
    pub layout: IndexLayout,
    pub records: Vec<Recorded>,
    pub index: BTreeMap<(String, String), usize>,
    pub entities: BTreeSet<String>,
}

impl Harness {
    pub fn new(control_root: PathBuf, engine_root: PathBuf, mode: Option<IndexLayout>) -> Self {
        assert!(!control_root.exists());
        assert!(!engine_root.exists());
        let control = Store::create(&control_root, StoreOptions::default()).unwrap();
        let layout = mode.unwrap_or(IndexLayout::Loose);
        let mut engine = match mode {
            Some(layout) => Engine::create_with_index(Layout::local(&engine_root), layout).unwrap(),
            None => Engine::create(&engine_root).unwrap(),
        };
        assert_eq!(engine.index_layout(), layout);
        let control_store = control.info().unwrap().store_id;
        let main = engine.pin("main", None).unwrap();
        assert_eq!((main.branch.as_str(), main.sequence), ("main", 0));
        let engine_store = main.store_id;
        let mut harness = Self {
            control,
            engine,
            control_store,
            engine_store,
            control_root,
            engine_root,
            layout,
            records: Vec::new(),
            index: BTreeMap::new(),
            entities: BTreeSet::new(),
        };
        let (cut, pin) = harness.pins_at("main", Some(0));
        assert_eq!((cut.sequence, pin.sequence), (0, 0));
        harness
    }

    pub fn pins_at(&mut self, branch: &str, sequence: Option<u64>) -> (BranchCut, Pin) {
        let cut = self.control.branch_pin(branch, sequence).unwrap();
        let pin = self.engine.pin(branch, sequence).unwrap();
        assert_eq!(cut.store_id, self.control_store);
        assert_eq!(pin.store_id, self.engine_store);
        assert_eq!(cut.branch, branch);
        assert_eq!(pin.branch, branch);
        assert_eq!(cut.sequence, pin.sequence);
        (cut, pin)
    }

    fn control_events(&self, branch: &str, sequence: u64) -> Vec<Version> {
        let cut = self.control.branch_pin(branch, Some(sequence)).unwrap();
        let page = self
            .control
            .branch_feed(
                &cut,
                sequence - 1,
                PageLimits {
                    rows: 1,
                    ..PageLimits::default()
                },
            )
            .unwrap();
        assert!(page.next.is_none());
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].sequence, sequence);
        assert_eq!(page.items[0].origin, branch);
        page.items[0]
            .events
            .iter()
            .map(|e| e.version.clone())
            .collect()
    }

    pub fn transact_at(
        &mut self,
        branch: &str,
        sequence: Option<u64>,
        request: TransactionRequest,
    ) -> Decision {
        let (cut, pin) = self.pins_at(branch, sequence);
        let base_seq = pin.sequence;
        let control_before = self.control.branch_pin(branch, None).unwrap();
        let engine_before = self.engine.pin(branch, None).unwrap();
        assert_eq!(control_before.sequence, engine_before.sequence);

        let expected = if branch == "main" {
            self.control
                .transact(
                    Cut {
                        store_id: cut.store_id,
                        sequence: base_seq,
                    },
                    &request,
                )
                .unwrap()
        } else {
            let result = self.control.branch_transact(&cut, &request).unwrap();
            assert_eq!(result.branch, branch);
            assert_eq!(result.branch_id, cut.branch_id);
            result.outcome
        };
        let decision = self.engine.transact(&pin, &request).unwrap();

        let committed = expected.status == TransactionStatus::Committed;
        let events = if committed {
            Some(self.control_events(branch, expected.sequence.unwrap()))
        } else {
            None
        };

        assert_eq!(decision.branch, branch);
        assert_eq!(decision.outcome.store_id, self.engine_store);
        assert_eq!(expected.store_id, self.control_store);
        assert_outcome_matches(&decision, &expected, base_seq);
        if let Some(events) = &events {
            assert_eq!(decision.events.as_slice(), events.as_slice());
            assert_eq!(decision.outcome.events as usize, events.len());
        } else {
            assert!(decision.events.is_empty());
            assert_eq!(expected.events, 0);
        }

        let control_after = self.control.branch_pin(branch, None).unwrap();
        let engine_after = self.engine.pin(branch, None).unwrap();
        assert_eq!(control_after.sequence, engine_after.sequence);
        let want_head = control_before.sequence + u64::from(committed);
        assert_eq!(control_after.sequence, want_head);
        if !committed {
            let control_page = self
                .control
                .branch_feed(
                    &control_after,
                    control_before.sequence,
                    PageLimits {
                        rows: 4,
                        ..PageLimits::default()
                    },
                )
                .unwrap();
            assert!(control_page.items.is_empty());
            let engine_page = self
                .engine
                .feed(&engine_after, control_before.sequence, 4)
                .unwrap();
            assert!(
                engine_page.is_empty(),
                "nonwrite advanced feed for {branch}/{}",
                request.request_id
            );
        }

        let mut touched = Vec::new();
        for mutation in &request.mutations {
            touched.push(mutation.entity.clone());
        }
        for condition in &request.conditions {
            match condition {
                Condition::Unchanged { entity }
                | Condition::Absent { entity }
                | Condition::Version { entity, .. } => touched.push(entity.clone()),
                Condition::Range { .. } | Condition::Empty { .. } | Condition::Head {} => {}
            }
        }
        self.entities.extend(touched);

        let id = request.request_id.clone();
        let key = (branch.to_owned(), id.clone());
        let position = self.records.len();
        assert!(
            self.index.insert(key, position).is_none(),
            "duplicate request ID in scope {branch}: {id}"
        );
        self.records.push(Recorded {
            branch: branch.to_owned(),
            id,
            base: base_seq,
            request,
            expected,
            decision: decision.clone(),
            events,
        });
        decision
    }

    pub fn control_outcome(&self, branch: &str, id: &str) -> Option<TransactionOutcome> {
        if branch == "main" {
            self.control.outcome(id).unwrap()
        } else {
            self.control
                .branch_outcome(branch, id)
                .unwrap()
                .map(|outcome| outcome.outcome)
        }
    }

    pub fn record(&self, branch: &str, id: &str) -> &Recorded {
        let index = self
            .index
            .get(&(branch.to_owned(), id.to_owned()))
            .unwrap_or_else(|| panic!("missing record {branch}/{id}"));
        &self.records[*index]
    }

    pub fn check_exact_retry(&mut self, branch: &str, id: &str) {
        let record = self.record(branch, id).clone();
        let control_before = self.control.branch_pin(branch, None).unwrap();
        let engine_before = self.engine.pin(branch, None).unwrap();
        let (cut, pin) = self.pins_at(branch, Some(record.base));

        let control_retry = if branch == "main" {
            self.control
                .transact(
                    Cut {
                        store_id: cut.store_id,
                        sequence: record.base,
                    },
                    &record.request,
                )
                .unwrap()
        } else {
            let result = self.control.branch_transact(&cut, &record.request).unwrap();
            assert_eq!(result.branch, branch);
            result.outcome
        };
        assert_eq!(control_retry, record.expected);
        let engine_retry = self.engine.transact(&pin, &record.request).unwrap();
        assert_eq!(engine_retry, record.decision);
        assert_eq!(
            self.engine.outcome(branch, id).unwrap(),
            Some(record.decision.clone())
        );
        assert_eq!(
            self.control_outcome(branch, id),
            Some(record.expected.clone())
        );

        let mut changed_body = record.request.clone();
        if let Some(mutation) = changed_body.mutations.first_mut() {
            match &mut mutation.operation {
                Operation::Put { payload } | Operation::Restore { payload } => payload.push('!'),
                Operation::Delete { reason } => reason.push('!'),
            }
        } else {
            changed_body.conditions.push(Condition::Absent {
                entity: "changed/guard".into(),
            });
        }
        assert_ne!(changed_body, record.request);
        self.assert_refused(branch, &cut, &pin, &changed_body);

        let mut changed_conditions = record.request.clone();
        changed_conditions.conditions.push(Condition::Head {});
        assert_ne!(changed_conditions, record.request);
        self.assert_refused(branch, &cut, &pin, &changed_conditions);

        let alt = if record.base < control_before.sequence {
            record.base + 1
        } else {
            assert!(record.base > 0);
            record.base - 1
        };
        let (alt_cut, alt_pin) = self.pins_at(branch, Some(alt));
        self.assert_refused(branch, &alt_cut, &alt_pin, &record.request);

        assert_eq!(
            self.control.branch_pin(branch, None).unwrap(),
            control_before
        );
        assert_eq!(self.engine.pin(branch, None).unwrap(), engine_before);
        assert_eq!(
            self.engine.outcome(branch, id).unwrap(),
            Some(record.decision)
        );
    }

    fn assert_refused(
        &mut self,
        branch: &str,
        cut: &BranchCut,
        pin: &Pin,
        request: &TransactionRequest,
    ) {
        assert!(
            matches!(
                self.engine.transact(pin, request),
                Err(Error::RequestConflict)
            ),
            "engine accepted changed intent {branch}/{}",
            request.request_id
        );
        if branch == "main" {
            assert!(
                matches!(
                    self.control.transact(
                        Cut {
                            store_id: cut.store_id,
                            sequence: cut.sequence,
                        },
                        request,
                    ),
                    Err(QoreError::RequestConflict)
                ),
                "control accepted changed intent {branch}/{}",
                request.request_id
            );
        } else {
            assert!(
                matches!(
                    self.control.branch_transact(cut, request),
                    Err(QoreError::RequestConflict)
                ),
                "control accepted changed intent {branch}/{}",
                request.request_id
            );
        }
    }

    pub fn reopen(self) -> Self {
        let Self {
            control,
            engine,
            control_store,
            engine_store,
            control_root,
            engine_root,
            layout,
            records,
            index,
            entities,
        } = self;
        drop(engine);
        drop(control);
        let control = Store::open(&control_root, StoreOptions::default()).unwrap();
        let mut engine = Engine::open(&engine_root).unwrap();
        assert_eq!(engine.index_layout(), layout);
        assert_eq!(control.info().unwrap().store_id, control_store);
        let main = engine.pin("main", None).unwrap();
        assert_eq!(main.store_id, engine_store);
        Self {
            control,
            engine,
            control_store,
            engine_store,
            control_root,
            engine_root,
            layout,
            records,
            index,
            entities,
        }
    }
}

pub(super) fn assert_outcome_matches(
    decision: &Decision,
    expected: &TransactionOutcome,
    base: u64,
) {
    let actual = &decision.outcome;
    assert_eq!(actual.request_id, expected.request_id);
    assert_eq!(actual.base, Some(base));
    assert_eq!(expected.base, Some(base));
    assert_eq!(actual.checked_through, expected.checked_through);
    assert_eq!(actual.status, expected.status);
    assert_eq!(actual.sequence, expected.sequence);
    assert_eq!(actual.events, expected.events);
    assert_eq!(actual.conflict, expected.conflict);
}

pub(super) fn assert_outcome_equals(
    actual: &TransactionOutcome,
    expected: &TransactionOutcome,
    actual_store: StoreId,
    expected_store: StoreId,
) {
    assert_eq!(actual.store_id, actual_store);
    assert_eq!(expected.store_id, expected_store);
    assert_eq!(actual.request_id, expected.request_id);
    assert_eq!(actual.base, expected.base);
    assert_eq!(actual.checked_through, expected.checked_through);
    assert_eq!(actual.status, expected.status);
    assert_eq!(actual.sequence, expected.sequence);
    assert_eq!(actual.events, expected.events);
    assert_eq!(actual.conflict, expected.conflict);
}

pub(super) fn put(entity: &str, payload: &str, event_time: i64) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(event_time),
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

pub(super) fn delete(entity: &str, reason: &str, event_time: i64) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(event_time),
        operation: Operation::Delete {
            reason: reason.into(),
        },
    }
}

pub(super) fn restore(entity: &str, payload: &str, event_time: i64) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(event_time),
        operation: Operation::Restore {
            payload: payload.into(),
        },
    }
}

pub(super) fn request(
    id: &str,
    conditions: Vec<Condition>,
    mutations: Vec<Mutation>,
) -> TransactionRequest {
    TransactionRequest {
        request_id: id.into(),
        conditions,
        mutations,
    }
}

pub(super) fn version(entity: &str, transaction: u64, ordinal: u16) -> Condition {
    Condition::Version {
        entity: entity.into(),
        version: qoredb::VersionId {
            transaction,
            ordinal,
        },
    }
}

pub(super) fn unchanged(entity: &str) -> Condition {
    Condition::Unchanged {
        entity: entity.into(),
    }
}

pub(super) fn absent(entity: &str) -> Condition {
    Condition::Absent {
        entity: entity.into(),
    }
}

pub(super) fn range(start: &str, end: &str) -> Condition {
    Condition::Range {
        start: start.into(),
        end: end.into(),
    }
}

pub(super) fn empty(start: &str, end: &str) -> Condition {
    Condition::Empty {
        start: start.into(),
        end: end.into(),
    }
}

pub(super) fn head() -> Condition {
    Condition::Head {}
}
