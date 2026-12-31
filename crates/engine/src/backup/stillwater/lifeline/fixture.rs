use super::wire::feed_digest;
use crate::{
    Condition, Cut, Mutation, Operation, PageLimits, Result, Store, StoreInfo, Transaction,
    TransactionRequest, TransactionStatus,
};

pub fn put(entity: &str, payload: &str, time: i64) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(time),
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

pub fn request(id: &str, mutations: Vec<Mutation>) -> TransactionRequest {
    TransactionRequest {
        request_id: id.into(),
        conditions: vec![Condition::Head {}],
        mutations,
    }
}

pub fn full_feed(store: &Store) -> Vec<Transaction> {
    let cut = store.pin(None).unwrap();
    let mut items = Vec::new();
    let mut after = 0u64;
    loop {
        let page = store.feed(cut, after, PageLimits::default()).unwrap();
        items.extend(page.items);
        match page.next {
            Some(next) => {
                assert!(next > after);
                after = next;
            }
            None => break,
        }
    }
    items
}

pub fn current_feed_digest(store: &Store) -> String {
    feed_digest(&full_feed(store))
}

pub struct Seeded {
    pub info: StoreInfo,
    pub old: Cut,
    pub cut: Cut,
    pub token: String,
    pub pending_through: u64,
}

pub fn seed(db: &mut Store) -> Result<Seeded> {
    db.index_text(None)?;
    let start = db.pin(None)?;
    let first = request("seed-a", vec![put("a", "blue 1", 1)]);
    let out = db.transact(start, &first)?;
    assert_eq!(out.status, TransactionStatus::Committed);

    let old = db.pin(None)?;
    let second = request(
        "seed-b",
        vec![put("b", "blue blue", 2), put("c", "blue three", 3)],
    );
    let out = db.transact(old, &second)?;
    assert_eq!(out.status, TransactionStatus::Committed);
    assert_eq!(out.events, 2);

    db.subscribe("ledger", 0)?;
    let delivery = db.subscriber("ledger")?.poll(PageLimits {
        rows: 2,
        ..Default::default()
    })?;
    assert_eq!(delivery.through, 2);
    let token = delivery.token.clone().expect("pending delivery token");
    let cut = db.pin(None)?;
    let info = db.info()?;
    assert_eq!(info.head, 2);
    assert_eq!(info.events, 3);
    assert_eq!(db.subscriber("ledger")?.status()?.acknowledged, 0);
    Ok(Seeded {
        info,
        old,
        cut,
        token,
        pending_through: delivery.through,
    })
}
