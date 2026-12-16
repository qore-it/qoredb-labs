//! Re-derive every mixed answer after a cold rebind of the same copy.
use super::answers::{
    at, cut, expect_at, expect_delivery, expect_point, expect_range, expect_search, expect_status,
    list, poll, token,
};
use super::plan::{Plan, Witness, grown_payload, main_feed, replay};
use super::records::{Branched, Corpus, FeedTx, TOKENS, WireTx, size, value};
use super::{FORK, NAME, Trial};
use crate::bench_frames::pool::code::packing::history::History;
use crate::bench_server::matched::{Result, ensure};
use crate::bench_server::protocol::{BranchCut, Connection, StoreId};
use qoredb_goals::GoalError;
use serde_json::{Value, json};

pub(in crate::bench_frames::pool::code::packing) fn verify(
    t: &Trial<'_>,
    h: &History,
    c: &mut Connection,
    evidence: &Value,
) -> Result<()> {
    let witness: Witness = serde_json::from_value(evidence.clone())?;
    let store = t.id;
    let n = h.writes.len() as u64;
    let plan = Plan {
        main: witness.growth.plan.clone(),
        fork: witness.fork.commit.clone(),
    };
    ensure(
        witness.seed.store == store
            && witness.seed.head == n
            && witness.seed.keys == h.keys
            && witness.growth.before == n
            && witness.growth.after == n + plan.main.len() as u64
            && witness.growth.commits == plan.main.len() as u64
            && (2..=24).contains(&witness.growth.commits),
        "the mixed witness belongs to another seed or plan",
    )?;
    let head = witness.growth.after;
    let seeded = Corpus::seeded(store, &h.writes);
    let (corpus, applied) = replay(&seeded, &plan);
    let events: u64 = applied.iter().map(|landed| landed.len() as u64).sum();
    ensure(
        events == witness.growth.events,
        "the replay and the witness disagree on the grown event count",
    )?;

    // The same copy and identity, with no new sealing of the external prefix.
    let info = c.info()?;
    let pin = c.pin(None)?;
    let sealed = c.call(json!({"op":"partitions"}))?;
    ensure(
        info.store_id == store
            && info.head == head
            && info.events == n + events
            && info.logical_payload_bytes == h.payload_bytes() + grown_payload(&plan)
            && pin == cut(store, head)
            && at(&sealed, "store_id")? == &json!(store)
            && at(&sealed, "head")? == &json!(head)
            && at(&sealed, "through")? == &json!(witness.seed.sealed),
        "the cold rebind changed the identity, the growth or the external prefix",
    )?;

    let grown = Grown {
        store,
        h,
        plan: &plan,
        applied: &applied,
        head,
        pin: pin.clone(),
    };
    let decoded = expect_feed(c, &grown)?;
    let audited = expect_audit(c, &grown, n + events)?;
    ensure(
        audited == decoded,
        "the paged logical audit disagrees with the feed charge",
    )?;

    // Old pins, the overwritten key and every grown record.
    for index in [0, (n / 2) as usize, (n - 1) as usize] {
        h.point(c, store, index)?;
    }
    let old = expect_point(c, &seeded, store, n, "record/0")?;
    ensure(
        old != expect_at(c, &corpus, &pin, "record/0")?,
        "the grown cut lost the revision of the seeded key",
    )?;
    for (commit, landed) in plan.main.iter().zip(&applied) {
        for (event, version) in commit.events.iter().zip(landed) {
            ensure(
                expect_at(c, &corpus, &pin, &event.entity)? == value(version)?,
                "a grown record changed its identity, predecessor or body",
            )?;
        }
    }
    let range = expect_range(c, &corpus, &pin, "record/")?;
    ensure(
        range.rank == witness.range.rank && range.rows == witness.range.rows,
        "the grown key-ordered page changed",
    )?;
    let ranked = expect_search(c, &corpus, &pin, "main", TOKENS[0])?;
    ensure(
        ranked.rank == witness.search.rank
            && ranked.hits == witness.search.hits
            && ranked.documents == witness.search.documents,
        "the grown ranked answer changed",
    )?;

    // Durable guarded decisions and the exact retry.
    ensure(
        c.call(json!({"op":"outcome","id":"mixed/conflict"}))? == witness.conflict,
        "the recorded conflict did not survive the rebind",
    )?;
    let submit = json!({"op":"transact","base":{"store_id":store,"sequence":n + 2},
        "request":{"request_id":"mixed/conflict",
            "conditions":[{"kind":"absent","entity":"/mixed/pair/a"}],
            "mutations":[{"entity":"/mixed/pair/a","event_time":null,
                "operation":{"kind":"put","payload":"mixed conflict probe"}}]}});
    ensure(
        c.call(submit)? == witness.conflict,
        "the exact guard retry changed after the rebind",
    )?;
    ensure(
        c.call(json!({"op":"outcome","id":"mixed/guarded"}))? == witness.guard,
        "the committed guard decision did not survive the rebind",
    )?;
    let receipt = c.commit(&h.writes[(witness.replay.sequence - 1) as usize])?;
    ensure(
        receipt.sequence == witness.replay.sequence
            && receipt.store_id == store
            && c.pin(None)? == cut(store, head),
        "an exact retry after the rebind created a new position",
    )?;

    // The by-reference fork, its decision and its branch-only version.
    let base = witness.fork.base.clone();
    let branch_cut = BranchCut {
        sequence: witness.fork.sequence,
        ..base.clone()
    };
    ensure(
        c.call(json!({"op":"pin","branch":FORK}))? == value(&branch_cut)?
            && c.call(json!({"op":"branch_outcome","branch":FORK,"id":"mixed/branch"}))?
                == witness.fork.outcome,
        "the named branch or its decision did not survive the rebind",
    )?;
    let mut forked = corpus.clone();
    let landed = forked.apply(&witness.fork.commit, (FORK, witness.fork.id));
    ensure(
        witness.fork.sequence == base.sequence + 1 && landed.len() == 1,
        "the branch position does not follow its recorded parent",
    )?;
    ensure(
        expect_at(c, &forked, &branch_cut, "/mixed/branch")? == witness.branch.point
            && expect_at(c, &forked, &branch_cut, "/mixed/branch")? == value(&landed[0])?,
        "the branch-only version did not survive the rebind",
    )?;
    ensure(
        c.call(json!({"op":"point","cut":pin,"entity":"/mixed/branch",
            "selector":"latest"}))?
            == Value::Null,
        "the branch-only version leaked into main",
    )?;
    expect_range(c, &forked, &branch_cut, "/mixed/")?;
    let branch_search = expect_search(c, &forked, &branch_cut, FORK, TOKENS[2])?;
    ensure(
        branch_search.rank == witness.branch.search.rank && branch_search.hits == 1,
        "the branch ranked answer changed after the rebind",
    )?;

    // The outstanding page, its token and a complete ordered catch-up.
    let pending = &witness.stream.pending;
    expect_status(
        &c.call(json!({"op":"subscription","name":NAME}))?,
        NAME,
        store,
        witness.stream.started,
        pending.after,
        Some(pending.through),
        head,
    )?;
    let page = poll(c, NAME, 1)?;
    let expected = grown.delivery(pending.through)?;
    expect_delivery(
        &page,
        NAME,
        store,
        pending.head,
        pending.after,
        &expected,
        Some(&pending.token),
    )?;
    ensure(
        expected[0].request_id == pending.requests[0],
        "the outstanding page no longer starts at the recorded request",
    )?;
    expect_status(
        &c.call(json!({"op":"ack","name":NAME,"token":pending.token}))?,
        NAME,
        store,
        witness.stream.started,
        pending.through,
        None,
        head,
    )?;
    let delivered = drain(c, NAME, witness.stream.started, &grown, pending.through)?;
    ensure(
        delivered == (pending.through + 1..=head).collect::<Vec<_>>(),
        "the surviving subscription skipped or repeated a position",
    )
}

/// The grown history and its replay, shared by the paged checks.
struct Grown<'a> {
    store: StoreId,
    h: &'a History,
    plan: &'a Plan,
    applied: &'a [Vec<Branched>],
    head: u64,
    pin: BranchCut,
}

impl Grown<'_> {
    fn tx(&self, index: usize) -> FeedTx {
        main_feed(self.store, self.h, self.plan, self.applied, index)
    }

    /// The single main transaction at `sequence` as a delivery reports it.
    fn delivery(&self, sequence: u64) -> Result<Vec<WireTx>> {
        let index = self
            .plan
            .main
            .iter()
            .position(|commit| commit.sequence == sequence)
            .ok_or_else(|| GoalError::Invalid("delivery position outside the plan".into()))?;
        Ok(vec![WireTx::of(
            self.store,
            &self.plan.main[index],
            &self.applied[index],
        )])
    }
}

fn drain(
    c: &mut Connection,
    name: &str,
    started: u64,
    grown: &Grown<'_>,
    after: u64,
) -> Result<Vec<u64>> {
    let head = grown.head;
    let mut delivered = Vec::new();
    let mut cursor = after;
    loop {
        let page = poll(c, name, 1)?;
        ensure(
            at(&page, "after")? == &json!(cursor),
            "the subscription resumed from another position",
        )?;
        let items = list(&page, "items")?;
        if items.is_empty() {
            ensure(
                cursor == head && at(&page, "token")? == &Value::Null,
                "the subscription stopped before the grown head",
            )?;
            return Ok(delivered);
        }
        ensure(items.len() == 1, "a budget page split a transaction")?;
        let sequence = at(&items[0], "sequence")?.as_u64().unwrap_or_default();
        let expected = grown.delivery(sequence)?;
        let proof = token(&page)?;
        expect_delivery(
            &page,
            name,
            grown.store,
            head,
            cursor,
            &expected,
            Some(&proof),
        )?;
        expect_status(
            &c.call(json!({"op":"ack","name":name,"token":proof}))?,
            name,
            grown.store,
            started,
            sequence,
            None,
            head,
        )?;
        delivered.push(sequence);
        cursor = sequence;
        ensure(cursor <= head, "the subscription passed the grown head")?;
    }
}

fn expect_feed(c: &mut Connection, grown: &Grown<'_>) -> Result<u64> {
    let head = grown.head;
    ensure(
        c.pin(Some(head))? == grown.pin,
        "the feed answered another pin",
    )?;
    let pin = &grown.pin;
    let mut after = 0u64;
    let mut decoded = 0u64;
    while after < head {
        let page = c.call(json!({"op":"feed","cut":pin,"after":after,
            "limits":{"rows":64,"examined":256}}))?;
        ensure(
            at(&page, "cut")? == &json!(pin),
            "feed answered a different cut",
        )?;
        let items = list(&page, "items")?;
        let mut charged = 0u64;
        for (offset, item) in items.iter().enumerate() {
            let tx = grown.tx((after + offset as u64) as usize);
            charged += size(&tx.charge())?;
            ensure(
                item == &value(&tx)?,
                "the committed order, identity or body changed",
            )?;
        }
        let count = items.len() as u64;
        ensure(
            count > 0 && count <= 64 && after + count <= head,
            "the feed page boundary changed",
        )?;
        ensure(
            at(&page, "examined")? == &json!(count)
                && at(&page, "decoded_bytes")? == &json!(charged),
            "the feed charged a different decoded size",
        )?;
        after += count;
        decoded += charged;
        ensure(
            at(&page, "next")? == &json!((after < head).then_some(after)),
            "the feed cursor changed",
        )?;
    }
    Ok(decoded)
}

fn expect_audit(c: &mut Connection, grown: &Grown<'_>, expected_events: u64) -> Result<u64> {
    let head = grown.head;
    let pin = &grown.pin;
    let mut after = 0u64;
    let mut decoded = 0u64;
    let mut events = 0u64;
    let mut payload = 0u64;
    while after < head {
        let page = c.call(json!({"op":"audit","cut":pin,"after":after}))?;
        ensure(
            at(&page, "cut")? == &json!(pin) && at(&page, "after")? == &json!(after),
            "the logical audit answered another cut",
        )?;
        let count = at(&page, "transactions")?.as_u64().unwrap_or_default();
        ensure(
            (1..=64).contains(&count) && after + count <= head,
            "the audit page boundary changed",
        )?;
        let mut charged = 0u64;
        for offset in 0..count {
            charged += size(&grown.tx((after + offset) as usize).charge())?;
        }
        ensure(
            at(&page, "decoded_bytes")? == &json!(charged),
            "the audit charged a different decoded size",
        )?;
        decoded += charged;
        events += at(&page, "events")?.as_u64().unwrap_or_default();
        payload += at(&page, "logical_payload_bytes")?
            .as_u64()
            .unwrap_or_default();
        after += count;
        ensure(
            at(&page, "next")? == &json!((after < head).then_some(after)),
            "the audit cursor changed",
        )?;
    }
    ensure(
        events == expected_events && payload == grown.h.payload_bytes() + grown_payload(grown.plan),
        "the paged logical audit changed the event or payload total",
    )?;
    Ok(decoded)
}
