//! Real commits and retry registry are the oracle, never a source at lookup.
use qoredb::{
    BranchCut, BranchTransaction, Condition, Conflict, Cut, Error, Mutation, Operation, PageLimits,
    Selector, Store, StoreOptions, TransactionOutcome, TransactionRequest, TransactionStatus,
    VersionId,
};

pub(super) const FORK: u64 = 8;
const DIVERGE: &str = "r0/0001";
const TOMB: &str = "r2/0002";
const COND0: Conflict = Conflict::Condition { index: 0 };
const WRITE0: Conflict = Conflict::Write { index: 0 };
type Req = TransactionRequest;

pub(super) struct Item {
    pub id: String,
    pub base: u64,
    pub request: Req,
    pub outcome: TransactionOutcome,
    pub order: Option<qoredb::BranchOrder>,
}

pub(super) struct History {
    pub store: Store,
    pub _dir: tempfile::TempDir,
    pub main: BranchCut,
    pub side: BranchCut,
    pub main_items: Vec<Item>,
    pub side_items: Vec<Item>,
    pub main_feed: Vec<BranchTransaction>,
    pub side_feed: Vec<BranchTransaction>,
}

pub(super) fn build() -> History {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let mut s = Store::create(&path, StoreOptions::default()).unwrap();
    let (mut mi, mut si) = (Vec::new(), Vec::new());
    for pos in 1..=32 {
        position(&mut s, &mut mi, pos, false);
        if pos == FORK {
            let base = s.branch_pin("main", Some(FORK)).unwrap();
            s.fork("side", &base).unwrap();
        }
        if (FORK + 1..=20).contains(&pos) {
            position(&mut s, &mut si, pos, true);
        }
    }
    let main = s.branch_pin("main", None).unwrap();
    let side = s.branch_pin("side", None).unwrap();
    assert_eq!(
        (main.sequence, side.sequence, side.branch.as_str()),
        (32, 20, "side")
    );
    // Change retry coverage without advancing either business feed.
    let request = tx(36, vec![Condition::Head {}], vec![]);
    let id = request.request_id.clone();
    assert!(s.outcome(&id).unwrap().is_none());
    let pin = s.pin(None).unwrap();
    let outcome = s.transact(pin, &request).unwrap();
    assert_eq!(outcome.status, TransactionStatus::ReadOnly);
    assert_eq!(s.branch_pin("main", None).unwrap(), main);
    assert_eq!(s.branch_pin("side", None).unwrap(), side);
    mi.push(Item {
        id,
        base: pin.sequence,
        request,
        outcome,
        order: None,
    });
    verify_items(&mut s, &side, &mi, &si);
    drop(s);
    let mut s = Store::open(&path, StoreOptions::default()).unwrap();
    assert_eq!(s.branch_pin("main", None).unwrap(), main);
    assert_eq!(s.branch_pin("side", None).unwrap(), side);
    verify_items(&mut s, &side, &mi, &si);
    let main_feed = feed(&s, &main, 0, &mi);
    let side_feed = feed(&s, &side, FORK, &si);
    History {
        _dir: dir,
        store: s,
        main,
        side,
        main_items: mi,
        side_items: si,
        main_feed,
        side_feed,
    }
}

fn position(s: &mut Store, items: &mut Vec<Item>, pos: u64, side: bool) {
    use TransactionStatus::{Committed, Conflict, ReadOnly};
    let mut submit = |base: u64, request: Req, status, conflict| {
        let id = request.request_id.clone();
        let (outcome, order) = if side {
            let pin = s.branch_pin("side", Some(base)).unwrap();
            let result = s.branch_transact(&pin, &request).unwrap();
            assert_eq!(result.branch_id, pin.branch_id);
            assert_eq!(s.branch_outcome("side", &id).unwrap().unwrap(), result);
            (result.outcome, Some(result.order))
        } else {
            let pin = s.pin(Some(base)).unwrap();
            (s.transact(pin, &request).unwrap(), None)
        };
        assert_eq!(outcome.request_id, id);
        assert_eq!(outcome.base, Some(base));
        assert_eq!(outcome.status, status);
        assert_eq!(outcome.conflict, conflict);
        assert_eq!(outcome.sequence, (status == Committed).then_some(pos));
        items.push(Item {
            id,
            base,
            request,
            outcome,
            order,
        });
    };
    submit(pos - 1, request_for(pos, side), Committed, None);
    match (side, pos) {
        (false, 2) | (true, 10) => {
            let missing = key(3, if side { 996 } else { 999 });
            let request = tx(
                33,
                vec![version(&missing, 1)],
                vec![put(key(1, 998), 41, pay(9001))],
            );
            submit(pos, request, Conflict, Some(COND0));
        }
        (false, 4) | (true, 11) => {
            let (prior, k) = if side { (9, DIVERGE) } else { (2, TOMB) };
            let stale = tx(
                34,
                vec![unchanged(k)],
                vec![put(key(1, 995), 42, pay(9002))],
            );
            submit(prior, stale, Conflict, Some(COND0));
            let write = tx(35, vec![], vec![put(k.into(), 43, pay(9003))]);
            submit(prior, write, Conflict, Some(WRITE0));
        }
        (true, 20) => {
            submit(
                pos,
                tx(36, vec![unchanged(DIVERGE)], vec![]),
                ReadOnly,
                None,
            );
        }
        _ => {}
    }
}

fn verify_items(s: &mut Store, side_cut: &BranchCut, main: &[Item], side: &[Item]) {
    for item in main {
        let base = Cut {
            store_id: side_cut.store_id,
            sequence: item.base,
        };
        let retry = s.transact(base, &item.request).unwrap();
        assert_eq!(retry, item.outcome, "main {}", item.id);
        let changed = changed_intent(item.request.clone());
        assert!(matches!(
            s.transact(base, &changed),
            Err(Error::RequestConflict)
        ));
        assert_eq!(s.outcome(&item.id).unwrap(), Some(item.outcome.clone()));
    }
    for item in side {
        let (mut base, changed) = (side_cut.clone(), changed_intent(item.request.clone()));
        base.sequence = item.base;
        let retry = s.branch_transact(&base, &item.request).unwrap();
        assert_eq!(retry.outcome, item.outcome, "side {}", item.id);
        assert_eq!(Some(retry.order), item.order);
        assert!(matches!(
            s.branch_transact(&base, &changed),
            Err(Error::RequestConflict)
        ));
        let stored = s.branch_outcome("side", &item.id).unwrap().unwrap();
        assert_eq!(stored, retry);
    }
}
pub(super) fn changed_intent(mut req: Req) -> Req {
    match req.mutations.first_mut() {
        Some(m) => match &mut m.operation {
            Operation::Put { payload } | Operation::Restore { payload } => payload.push('x'),
            Operation::Delete { reason } => reason.push('x'),
        },
        None => req.conditions.push(Condition::Absent {
            entity: key(0, 996),
        }),
    }
    req
}

fn feed(s: &Store, cut: &BranchCut, after: u64, items: &[Item]) -> Vec<BranchTransaction> {
    let page = s.branch_feed(cut, after, PageLimits::default()).unwrap();
    assert_eq!((&page.cut, page.next), (cut, None));
    let feed = &page.items;
    assert_eq!(feed.len() as u64, cut.sequence - after);
    assert!(feed.windows(2).all(|w| w[0].order < w[1].order));
    let committed: Vec<_> = items
        .iter()
        .filter(|i| i.outcome.sequence.is_some())
        .collect();
    assert_eq!(committed.len(), feed.len());
    let mut bytes = 0;
    let mut events = 0;
    for (item, tx) in committed.iter().zip(feed) {
        assert_eq!(tx.request_id, item.id);
        assert_eq!(tx.origin_id, cut.branch_id);
        assert_eq!(item.outcome.sequence, Some(tx.sequence));
        assert_eq!(usize::from(item.outcome.events), tx.events.len());
        assert_eq!(item.request.mutations.len(), tx.events.len());
        for (m, e) in item.request.mutations.iter().zip(&tx.events) {
            assert_eq!(e.version.entity, m.entity);
            assert_eq!(e.version.operation, m.operation);
            assert_eq!(e.version.event_time, m.event_time);
            bytes += m.operation.payload().map_or(0, str::len) as u64;
            events += 1;
        }
    }
    let audit = s.branch_audit(cut, after, PageLimits::default()).unwrap();
    assert_eq!(audit.next, None);
    assert_eq!(
        (
            audit.transactions,
            audit.events,
            audit.logical_payload_bytes
        ),
        (feed.len(), events, bytes)
    );
    page.items
}

fn request_for(pos: u64, side: bool) -> Req {
    let mutations = mutations(pos, side);
    let conditions = match version_prev(side, pos) {
        Some((entity, transaction)) => vec![version(entity, transaction)],
        None => vec![Condition::Absent {
            entity: mutations[0].entity.clone(),
        }],
    };
    tx(pos, conditions, mutations)
}
fn version(entity: &str, transaction: u64) -> Condition {
    Condition::Version {
        entity: entity.into(),
        version: VersionId {
            transaction,
            ordinal: 0,
        },
    }
}
fn unchanged(entity: &str) -> Condition {
    Condition::Unchanged {
        entity: entity.into(),
    }
}
fn tx(id: u64, conditions: Vec<Condition>, mutations: Vec<Mutation>) -> Req {
    Req {
        request_id: req(id),
        conditions,
        mutations,
    }
}
fn version_prev(side: bool, pos: u64) -> Option<(&'static str, u64)> {
    match (side, pos) {
        (false, 9) => Some((DIVERGE, 1)),
        (false, 13) => Some((TOMB, 3)),
        (false, 18) => Some((DIVERGE, 9)),
        (false, 26) => Some((TOMB, 13)),
        (false, 27) => Some((DIVERGE, 18)),
        (true, 10) => Some((DIVERGE, 1)),
        (true, 16) => Some((DIVERGE, 10)),
        _ => None,
    }
}
fn mutations(pos: u64, side: bool) -> Vec<Mutation> {
    let count = 2 + (pos as usize * 7 + if side { 1 } else { 0 }) % 3;
    let (mut used, mut out) = (0u8, Vec::with_capacity(count));
    for ord in 0..count {
        if let Some((range, mutation)) = special(pos, side, ord) {
            assert_eq!(used & (1 << range), 0);
            used |= 1 << range;
            out.push(mutation);
        } else {
            let range = pick_range(pos, ord, &mut used);
            out.push(put(
                range_key(side, range, pos, ord),
                at(pos, ord),
                pay(seed(pos, side, ord)),
            ));
        }
    }
    out
}
fn special(pos: u64, side: bool, ord: usize) -> Option<(u8, Mutation)> {
    if ord != 0 {
        return None;
    }
    let (seed, time) = (seed(pos, side, ord), at(pos, ord));
    Some(match (side, pos) {
        (false, 3) => (2, put(TOMB.into(), time, pay(seed))),
        (false, 13) => (2, delete(TOMB, time, seed)),
        (false, 26) => (2, restore(TOMB, time, pay(seed))),
        (false, 1 | 9 | 18 | 27) | (true, 10 | 16) => (0, put(DIVERGE.into(), time, pay(seed))),
        _ => return None,
    })
}
fn pick_range(pos: u64, ord: usize, used: &mut u8) -> u8 {
    let mut range = (pos as usize + ord) % 4;
    while *used & (1 << range) != 0 {
        range = (range + 1) % 4;
    }
    *used |= 1 << range;
    range as u8
}
fn mutation(entity: impl Into<String>, time: i64, operation: Operation) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(time),
        operation,
    }
}
fn put(e: String, t: i64, p: String) -> Mutation {
    mutation(e, t, Operation::Put { payload: p })
}
fn delete(e: &str, t: i64, seed: u64) -> Mutation {
    mutation(
        e,
        t,
        Operation::Delete {
            reason: format!("rm/{seed:04}"),
        },
    )
}
fn restore(e: &str, t: i64, p: String) -> Mutation {
    mutation(e, t, Operation::Restore { payload: p })
}
fn req(n: u64) -> String {
    format!("rq/{n:04}")
}
fn key(range: u8, n: u64) -> String {
    format!("r{range}/{n:04}")
}
fn range_key(side: bool, range: u8, pos: u64, ord: usize) -> String {
    key(
        range,
        (if side { 500 } else { 0 }) + pos * 10 + ord as u64 + 10,
    )
}
fn seed(pos: u64, side: bool, ord: usize) -> u64 {
    (if side { 5000 } else { 0 }) + pos * 10 + ord as u64
}
fn at(pos: u64, ord: usize) -> i64 {
    if matches!(pos, 6 | 11 | 16 | 18 | 29) {
        5 + pos as i64 * 3 + ord as i64
    } else {
        100 * pos as i64 + ord as i64 * 7
    }
}
fn pay(seed: u64) -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let len = 100 + (seed as usize * 37) % 301;
    let (mut out, mut x) = (
        String::with_capacity(len),
        seed.wrapping_mul(6364136223846793005).wrapping_add(1),
    );
    for _ in 0..len {
        x = x
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        out.push(ALPHABET[((x >> 33) as usize) % ALPHABET.len()] as char);
    }
    out
}
#[test]
fn history_shape_has_guard_conflicts_and_read_only() {
    let h = build();
    assert_eq!((FORK, h.main.sequence, h.side.sequence), (8, 32, 20));
    assert_eq!(
        (
            h.main_feed.len(),
            h.side_feed.len(),
            h.main_items.len(),
            h.side_items.len()
        ),
        (32, 12, 36, 16)
    );
    let mk = key(3, 999);
    let missing = h.main_items.iter().find(|i| {
        i.outcome.conflict == Some(COND0)
            && matches!(i.request.conditions.as_slice(), [Condition::Version { entity, .. }] if entity == &mk)
    }).expect("missing guard conflict");
    assert_eq!(missing.outcome.status, TransactionStatus::Conflict);
    assert_eq!(
        h.store
            .branch_point(&h.main, &mk, Selector::Latest)
            .unwrap(),
        None
    );
    let stale = h.main_items.iter().find(|i| {
        i.outcome.conflict == Some(COND0)
            && matches!(i.request.conditions.as_slice(), [Condition::Unchanged { entity }] if entity.as_str() == TOMB)
    }).expect("stale guard conflict");
    assert_eq!(stale.outcome.status, TransactionStatus::Conflict);
    assert!(
        h.store
            .branch_point(&h.main, TOMB, Selector::Latest)
            .unwrap()
            .unwrap()
            .version
            .id
            .transaction
            > stale.base
    );
    let ro = h
        .main_items
        .iter()
        .find(|i| i.outcome.status == TransactionStatus::ReadOnly)
        .expect("read-only");
    assert!(ro.request.mutations.is_empty() && ro.outcome.sequence.is_none());
    assert!(
        h.side_items
            .iter()
            .any(|i| i.outcome.status == TransactionStatus::ReadOnly)
    );
    assert!(
        h.side_items
            .iter()
            .filter(|i| i.outcome.status == TransactionStatus::Conflict)
            .count()
            >= 3
    );
    let reused = h
        .side_items
        .iter()
        .filter(|s| {
            h.main_items
                .iter()
                .any(|m| m.id == s.id && m.request != s.request)
        })
        .count();
    assert_eq!(reused, h.side_items.len());
    assert!(
        h.side_items
            .iter()
            .filter(|i| i.outcome.status == TransactionStatus::Committed)
            .all(|i| (9..=20).contains(&i.outcome.sequence.unwrap()))
    );
}
