//! Retries, outcomes, pinned cursors and a durable consumer page across sealing.
use super::super::history::History;
use super::super::{Host, Local, Peer, Result, Run, ensure, invalid};
use super::{Fixture, Partition, Status};
use crate::check_store::model::{self, Hit, Selection};
use crate::check_store::runner::support;
use serde_json::{Value, json};

fn item(view: &Local, hit: &Hit) -> Value {
    json!({
        "version": view.version(&hit.version),
        "score": {"numerator":hit.numerator,"denominator":hit.denominator},
    })
}

fn retry_moved(peer: &mut Peer, f: &History) -> Result<()> {
    let last = 17;
    ensure(
        peer.rpc(json!({"op":"commit","request":f.requests[last]}))? == f.receipts[last],
        "retry after sealing changed the acknowledgement",
    )?;
    let mut changed = f.requests[last].clone();
    changed["mutations"][0]["operation"]["payload"] = json!("replaced after sealing");
    let conflict = peer
        .rpc(json!({"op":"commit","request":changed}))
        .err()
        .ok_or_else(|| invalid("changed intent was accepted after sealing"))?;
    ensure(
        conflict
            .to_string()
            .contains("service error request_conflict:"),
        "changed intent failed with the wrong reason",
    )
}

fn delivery(f: &History, page: &Value, after: usize, through: usize) -> Result<()> {
    let replay = model::replay(&f.view.plan, through)?;
    let items: Vec<_> = replay.transactions[after..through]
        .iter()
        .map(|tx| support::expected_transaction(&replay, tx, &f.store))
        .collect();
    ensure(
        page["after"] == after
            && page["through"] == through
            && page["cut"] == json!({"store_id":f.store,"sequence":through})
            && page["items"] == json!(items)
            && page["token"]
                .as_str()
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())),
        "consumer page differs from the independent replay",
    )
}

pub(super) fn exercise(run: &mut Run<'_>, f: &mut Fixture, policy: &Partition) -> Result<()> {
    let server = Host::partitioned(run, &f.part, f.store, policy, "partition-retry.log")?;
    let f = &mut f.history;
    let mut peer = server.connect()?;
    let start = Status::read(&mut peer)?;
    start.invariants(policy, f.store)?;
    let cut = f.view.cut(f.view.head());
    ensure(
        start.head == 18 && f.view.head() == start.head && start.through == 12 && !start.pending,
        "retry store is not at the drained prefix",
    )?;
    let outcome = peer.rpc(json!({"op":"outcome","id":"partition/18"}))?;
    ensure(
        outcome
            == json!({"store_id":f.store,"request_id":"partition/18","base":null,
        "checked_through":17,"status":"committed","sequence":18,"events":1,"conflict":null}),
        "the initial retained outcome differs from its receipt",
    )?;

    let expected = model::answer(&f.view.plan, "qzpart", Selection::Latest, 18)?;
    ensure(expected.hits.len() == 3, "the pinned scan needs three hits")?;
    let first = peer.rpc(
        json!({"op":"search","cut":cut,"text":"qzpart","options":{"selector":"latest","rows":1}}),
    )?;
    ensure(
        first["path"] == "scan"
            && first["items"] == json!([item(&f.view, &expected.hits[0])])
            && first["next"].is_string(),
        "the first pinned scan page differs from replay",
    )?;
    let subscribed = peer.rpc(json!({"op":"subscribe","name":"remote-part","after":15}))?;
    ensure(
        subscribed["head"] == 18 && subscribed["acknowledged"] == 15,
        "subscription did not start before the last three hot positions",
    )?;
    let poll = json!({"op":"poll","name":"remote-part","wait_ms":0,
        "limits":{"rows":8,"bytes":8 * 1024 * 1024,"examined":256}});
    let page = peer.rpc(poll.clone())?;
    delivery(f, &page, 15, 18)?;

    for n in 19..=21 {
        f.commit(&mut peer, n)?;
    }
    let advanced = Status::wait(&mut peer, policy, f.store, 15)?;
    ensure(
        advanced.hot_rows == crate::check_store::partition::HOT_ROWS
            && !advanced.pending
            && advanced.moved_transactions == 3
            && advanced.batches == 1,
        "writes did not seal the oldest batch",
    )?;
    for n in 22..=24 {
        f.commit(&mut peer, n)?;
    }
    let done = Status::wait(&mut peer, policy, f.store, 18)?;
    ensure(
        done.hot_rows == crate::check_store::partition::HOT_ROWS
            && done.moved_transactions == 6
            && done.batches == 2,
        "the second live batch did not resume at the verified prefix",
    )?;
    ensure(
        peer.rpc(poll.clone())? == page,
        "the outstanding consumer page changed when frames were sealed",
    )?;
    retry_moved(&mut peer, f)?;
    ensure(
        peer.rpc(json!({"op":"outcome","id":"partition/18"}))? == outcome,
        "a retained outcome changed after sealing",
    )?;
    let second = peer.rpc(json!({
        "op":"search","cut":cut,"text":"qzpart",
        "options":{"selector":"latest","rows":2,"after":first["next"]}
    }))?;
    ensure(
        second["items"]
            == json!([
                item(&f.view, &expected.hits[1]),
                item(&f.view, &expected.hits[2])
            ])
            && second.get("next") == Some(&Value::Null),
        "a pinned cursor changed after frames were sealed beneath it",
    )?;
    let token = page["token"]
        .as_str()
        .ok_or_else(|| invalid("missing consumer token"))?;
    let ack = peer.rpc(json!({"op":"ack","name":"remote-part","token":token}))?;
    ensure(
        ack["acknowledged"] == 18 && ack["lag"] == 6 && ack["pending_through"].is_null(),
        "the ACK skipped or repeated a sealed transaction",
    )?;
    let next = peer.rpc(poll)?;
    delivery(f, &next, 18, 24)?;
    let token = next["token"]
        .as_str()
        .ok_or_else(|| invalid("missing second consumer token"))?;
    let ack = peer.rpc(json!({"op":"ack","name":"remote-part","token":token}))?;
    ensure(
        ack["acknowledged"] == 24 && ack["lag"] == 0,
        "the second ACK did not cover the acknowledged head",
    )?;
    let subscription = peer.rpc(json!({"op":"subscription","name":"remote-part"}))?;
    ensure(
        subscription["acknowledged"] == 24
            && subscription["head"] == 24
            && subscription["lag"] == 0,
        "consumer state is inconsistent after the ACK",
    )?;
    let pinned = peer.rpc(json!({"op":"point","cut":cut,"entity":"/partition/a",
        "selector":"latest"}))?;
    let replay = model::replay(&f.view.plan, 18)?;
    let version = model::point(&replay, 18, "/partition/a", Selection::Latest)?
        .ok_or_else(|| invalid("pinned entity missing from replay"))?;
    ensure(
        pinned == f.view.version(&version),
        "a pinned point changed after later frames were sealed",
    )?;
    server.finish(run)
}
