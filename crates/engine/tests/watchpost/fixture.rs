use super::wire::{
    BASE_SCHEMA, BaseSnapshot, Captured, Effect, Selection, Snapshot, digest_json, seal_snapshot,
};
use qoredb::{
    CommitRequest, Condition, Conflict, Cut, Mutation, Operation, PageLimits, Store, StoreOptions,
    Transaction, TransactionOutcome, TransactionRequest, TransactionStatus, VersionId,
};
use std::collections::BTreeMap;
use std::ops::Range;
pub const MAX_UNRESOLVED: usize = 8;
pub const CONSUMER: &str = "ledger";
fn options() -> StoreOptions {
    StoreOptions::default()
}
fn put(entity: &str, payload: &str, time: i64) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(time),
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}
fn req(id: &str, conditions: Vec<Condition>, mutations: Vec<Mutation>) -> TransactionRequest {
    TransactionRequest {
        request_id: id.into(),
        conditions,
        mutations,
    }
}
fn head() -> Vec<Condition> {
    vec![Condition::Head {}]
}
fn version(entity: &str, transaction: u64, ordinal: u16) -> Vec<Condition> {
    vec![Condition::Version {
        entity: entity.into(),
        version: VersionId {
            transaction,
            ordinal,
        },
    }]
}
fn req_head(id: &str, mutations: Vec<Mutation>) -> TransactionRequest {
    req(id, head(), mutations)
}
fn req_ver(
    id: &str,
    entity: &str,
    tx: u64,
    ordinal: u16,
    mutations: Vec<Mutation>,
) -> TransactionRequest {
    req(id, version(entity, tx, ordinal), mutations)
}
fn sub(store: &Store) -> qoredb::Subscriber {
    store.subscriber(CONSUMER).unwrap()
}
fn poll(store: &Store) -> qoredb::Delivery {
    sub(store).poll(PageLimits::default()).unwrap()
}
#[derive(Default)]
pub struct Counts {
    pub writes: usize,
    pub conflicts: usize,
    pub read_only: usize,
    pub acks: usize,
    pub retry_checks: usize,
    pub max_unresolved: usize,
}
pub struct Fixture {
    pub snapshots: Vec<Snapshot>,
    pub selections: Vec<Selection>,
    pub counts: Counts,
    pub base_changed: bool,
    pub equal_feed_same: bool,
    pub equal_feed_diff_retry: bool,
    pub equal_feed_diff_checkpoint: bool,
}
fn feed_of(store: &Store) -> Vec<Transaction> {
    let cut = store.pin(None).unwrap();
    let mut items = Vec::new();
    let mut after = 0u64;
    loop {
        let page = store.feed(cut, after, PageLimits::default()).unwrap();
        items.extend(page.items);
        match page.next {
            Some(next) if next > after => after = next,
            Some(_) => unreachable!(),
            None => break,
        }
    }
    items
}
struct Hist {
    store: Store,
    ids: Vec<String>,
    effects: Vec<Effect>,
    counts: Counts,
    unresolved: usize,
}
impl Hist {
    fn capture(&self) -> Captured {
        let info = self.store.info().unwrap();
        let outcomes = self
            .ids
            .iter()
            .map(|id| (id.clone(), self.store.outcome(id).unwrap().unwrap()))
            .collect::<BTreeMap<_, _>>();
        let consumer_acknowledged = sub(&self.store).status().unwrap().acknowledged;
        Captured {
            info,
            feed_sha256: digest_json(&feed_of(&self.store)),
            retry_sha256: digest_json(&outcomes),
            consumer_acknowledged,
        }
    }
    fn base(&self) -> BaseSnapshot {
        let state = self.capture();
        BaseSnapshot {
            schema: BASE_SCHEMA.into(),
            cut: Cut {
                store_id: state.info.store_id,
                sequence: state.info.head,
            },
            state,
        }
    }
    fn seal(&self, base: &BaseSnapshot, range: Range<usize>, generation: u64) -> Snapshot {
        let records = self.effects[range]
            .iter()
            .enumerate()
            .map(|(i, effect)| {
                let mut effect = effect.clone();
                effect.index = i as u64 + 1;
                effect
            })
            .collect();
        seal_snapshot(base.clone(), self.capture(), records, generation)
    }
    fn bump(&mut self) {
        self.unresolved += 1;
        self.counts.max_unresolved = self.counts.max_unresolved.max(self.unresolved);
        assert!(self.unresolved <= MAX_UNRESOLVED);
    }
    fn dec(&mut self, base: Cut, request: TransactionRequest) -> TransactionOutcome {
        self.try_dec(base, request).unwrap()
    }

    fn try_dec(
        &mut self,
        base: Cut,
        request: TransactionRequest,
    ) -> Result<TransactionOutcome, &'static str> {
        if self.unresolved >= MAX_UNRESOLVED {
            return Err("capacity");
        }
        let outcome = self.store.transact(base, &request).unwrap();
        match outcome.status {
            TransactionStatus::Committed => self.counts.writes += 1,
            TransactionStatus::Conflict => self.counts.conflicts += 1,
            TransactionStatus::ReadOnly => self.counts.read_only += 1,
        }
        self.effects.push(Effect {
            index: 0,
            store_id: base.store_id,
            request_id: outcome.request_id.clone(),
            outcome: Some(outcome.clone()),
            acknowledged: None,
        });
        self.ids.push(outcome.request_id.clone());
        self.bump();
        Ok(outcome)
    }
    fn retry(&mut self, base: Cut, request: &TransactionRequest, expected: &TransactionOutcome) {
        let before = self.store.info().unwrap();
        let feed = digest_json(&feed_of(&self.store));
        assert_eq!(self.store.transact(base, request).unwrap(), *expected);
        assert_eq!(self.store.info().unwrap(), before);
        assert_eq!(digest_json(&feed_of(&self.store)), feed);
        self.counts.retry_checks += 1;
    }
    fn ack_once(&self, token: &str, expected: u64) {
        assert_eq!(sub(&self.store).ack(token).unwrap().acknowledged, expected);
    }
    fn record_ack(&mut self, token: &str, acknowledged: u64) {
        assert!(self.unresolved < MAX_UNRESOLVED);
        self.ack_once(token, acknowledged);
        self.effects.push(Effect {
            index: 0,
            store_id: self.store.info().unwrap().store_id,
            request_id: CONSUMER.into(),
            outcome: None,
            acknowledged: Some(acknowledged),
        });
        self.counts.acks += 1;
        self.bump();
    }
}

pub fn capacity_check(root: &std::path::Path) -> (usize, usize) {
    let mut store = Store::create(root.join("capacity"), options()).unwrap();
    store.subscribe(CONSUMER, 0).unwrap();
    let mut h = Hist {
        store,
        ids: vec![],
        effects: vec![],
        counts: Counts::default(),
        unresolved: 0,
    };
    let base = h.base();
    for i in 0..MAX_UNRESOLVED {
        let result = h.dec(base.cut, req_head(&format!("read-{i}"), vec![]));
        assert_eq!(result.status, TransactionStatus::ReadOnly);
    }
    let snapshot = h.seal(&base, 0..MAX_UNRESOLVED, 1);
    super::wire::select(&snapshot, &snapshot.selection()).unwrap();
    let ninth = req_head("read-8", vec![]);
    let refusal = h.try_dec(base.cut, ninth.clone()).unwrap_err();
    assert_eq!(refusal, "capacity");
    assert!(h.store.outcome(&ninth.request_id).unwrap().is_none());
    assert_eq!(h.store.info().unwrap(), base.state.info);
    h.unresolved = 0;
    assert_eq!(h.dec(base.cut, ninth).status, TransactionStatus::ReadOnly);
    let oversized = h.seal(&base, 0..MAX_UNRESOLVED + 1, 2);
    assert_eq!(
        super::wire::select(&oversized, &oversized.selection()),
        Err("capacity")
    );
    (snapshot.records.len(), usize::from(refusal == "capacity"))
}

pub fn build(root: &std::path::Path) -> Fixture {
    let source = root.join("source");
    let mut store = Store::create(&source, options()).unwrap();
    store
        .commit(&CommitRequest {
            request_id: "seed".into(),
            mutations: vec![put("doc/a", "alpha", 1)],
        })
        .unwrap();
    store.subscribe(CONSUMER, 0).unwrap();
    let mut h = Hist {
        store,
        ids: vec!["seed".into()],
        effects: Vec::new(),
        counts: Counts::default(),
        unresolved: 0,
    };
    let token1 = poll(&h.store).token.unwrap();
    let base0 = h.base();
    let snap0 = h.seal(&base0, 0..0, 0);
    let cut1 = h.store.pin(None).unwrap();
    let w_multi = h.dec(
        cut1,
        req_head(
            "w-multi",
            vec![put("doc/a", "alpha2", 2), put("doc/b", "beta", 2)],
        ),
    );
    assert_eq!(
        (w_multi.status, w_multi.sequence, w_multi.events),
        (TransactionStatus::Committed, Some(2), 2)
    );
    let c_stale = h.dec(cut1, req_head("c-stale", vec![put("doc/c", "blocked", 3)]));
    assert_eq!(c_stale.status, TransactionStatus::Conflict);
    assert_eq!(c_stale.conflict, Some(Conflict::Condition { index: 0 }));
    let cut2 = h.store.pin(None).unwrap();
    let r_read = h.dec(cut2, req_head("r-read-only", Vec::new()));
    assert_eq!(r_read.status, TransactionStatus::ReadOnly);
    let snap1 = h.seal(&base0, 0..3, 1);
    h.unresolved = 0;
    let before = h.store.info().unwrap();
    let before_feed = digest_json(&feed_of(&h.store));
    let n_nonwrite = h.dec(cut2, req_ver("n-nonwrite", "doc/b", 2, 1, Vec::new()));
    assert_eq!(n_nonwrite.status, TransactionStatus::ReadOnly);
    assert_eq!(
        (h.store.info().unwrap(), digest_json(&feed_of(&h.store))),
        (before, before_feed.clone())
    );
    h.record_ack(&token1, 1);
    h.ack_once(&token1, 1);
    h.counts.retry_checks += 1;
    assert_eq!(
        (h.store.info().unwrap(), digest_json(&feed_of(&h.store))),
        (before, before_feed)
    );
    let snap2 = h.seal(&base0, 0..5, 2);
    h.unresolved = 0;
    let equal_feed_same = snap1.state.info.store_id == snap2.state.info.store_id
        && snap1.state.info.head == snap2.state.info.head
        && snap1.state.info.events == snap2.state.info.events
        && snap1.state.feed_sha256 == snap2.state.feed_sha256;
    let equal_feed_diff_retry = snap1.state.retry_sha256 != snap2.state.retry_sha256;
    let equal_feed_diff_checkpoint =
        snap1.state.consumer_acknowledged != snap2.state.consumer_acknowledged;
    let base1 = BaseSnapshot {
        schema: BASE_SCHEMA.into(),
        cut: Cut {
            store_id: h.store.info().unwrap().store_id,
            sequence: 2,
        },
        state: h.capture(),
    };
    let cut3 = h.store.pin(None).unwrap();
    let w_change = h.dec(
        cut3,
        req_ver("w-change", "doc/b", 2, 1, vec![put("doc/d", "delta", 4)]),
    );
    assert_eq!(
        (w_change.status, w_change.sequence),
        (TransactionStatus::Committed, Some(3))
    );
    let cut4 = h.store.pin(None).unwrap();
    let lost_req = req(
        "lost-reply",
        vec![Condition::Unchanged {
            entity: "doc/b".into(),
        }],
        vec![put("doc/e", "echo", 5)],
    );
    let lost = h.dec(cut4, lost_req.clone());
    assert_eq!(
        (lost.status, lost.sequence),
        (TransactionStatus::Committed, Some(4))
    );
    h.retry(cut4, &lost_req, &lost);
    let delivery2 = poll(&h.store);
    assert_eq!(delivery2.through, 4);
    let token2 = delivery2.token.unwrap();
    h.record_ack(&token2, 4);
    h.ack_once(&token2, 4);
    h.counts.retry_checks += 1;
    let cut5 = h.store.pin(None).unwrap();
    let n_final_req = req_ver("n-final", "doc/e", 4, 0, Vec::new());
    let n_final = h.dec(cut5, n_final_req.clone());
    assert_eq!(n_final.status, TransactionStatus::ReadOnly);
    h.retry(cut5, &n_final_req, &n_final);
    assert_eq!(
        h.dec(cut5, req_head("r2-read-only", Vec::new())).status,
        TransactionStatus::ReadOnly
    );
    assert_eq!(h.effects.len(), 10);
    let snap3 = h.seal(&base1, 5..10, 3);
    assert!(snap3.tip.base_sha256 != snap2.tip.base_sha256);
    assert_eq!(
        (
            snap3.state.info.head,
            snap3.state.info.events,
            snap3.state.consumer_acknowledged
        ),
        (4, 5, 4)
    );
    assert_eq!(
        (
            h.counts.writes,
            h.counts.conflicts,
            h.counts.read_only,
            h.counts.acks
        ),
        (3, 1, 4, 2)
    );
    let terminal = snap3.state.info;
    let terminal_feed = snap3.state.feed_sha256.clone();
    drop(h.store);
    let reopened = Store::open(&source, options()).unwrap();
    assert_eq!(reopened.info().unwrap(), terminal);
    assert_eq!(digest_json(&feed_of(&reopened)), terminal_feed);
    assert_eq!(sub(&reopened).status().unwrap().acknowledged, 4);
    assert_eq!(
        reopened.outcome("lost-reply").unwrap().as_ref(),
        Some(&lost)
    );
    drop(reopened);
    let snapshots = vec![snap0, snap1, snap2, snap3];
    let selections = snapshots.iter().map(Snapshot::selection).collect();
    Fixture {
        snapshots,
        selections,
        counts: h.counts,
        base_changed: true,
        equal_feed_same,
        equal_feed_diff_retry,
        equal_feed_diff_checkpoint,
    }
}
