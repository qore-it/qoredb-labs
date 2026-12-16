//! Exercise the restored lineage through persistent, independent client sessions.
mod compact;
mod extent;
mod groups;
mod history;
mod maintenance;
mod packing;
mod partition;
mod placement;
mod proof;
mod reads;
mod reflink;
mod scrub;
mod tier;
mod transport;
mod window;
pub(in crate::check_store) use compact::CHECKS as COMPACT_CHECKS;
pub(in crate::check_store) use extent::CHECKS as EXTENT_CHECKS;
pub(in crate::check_store) use groups::GROUP_CHECKS;
pub(in crate::check_store) use maintenance::MAINTENANCE_CHECKS;
pub(in crate::check_store) use packing::CHECKS as PACKING_CHECKS;
pub(in crate::check_store) use packing::plan::CHECKS as PACKING_PLAN_CHECKS;
pub(in crate::check_store) use partition::PARTITION_CHECKS;
pub(in crate::check_store) use placement::CHECKS as PLACEMENT_CHECKS;
pub(in crate::check_store) use proof::CHECKS as PROOF_CHECKS;
pub(in crate::check_store) use reflink::CHECKS as REFLINK_CHECKS;
pub(in crate::check_store) use scrub::CHECKS as SCRUB_CHECKS;
pub(in crate::check_store) use tier::CODE_CHECKS;
pub(in crate::check_store) use tier::DONOR_CHECKS;
pub(in crate::check_store) use tier::MIRROR_CHECKS;
pub(in crate::check_store) use tier::POOL_CHECKS;
pub(in crate::check_store) use tier::TIER_CACHE_CHECKS;
pub(in crate::check_store) use tier::TIER_CHECKS;
pub(in crate::check_store) use tier::TIER_READ_CHECKS;
pub(in crate::check_store) use window::CHECKS as WINDOW_CHECKS;

use super::{Run, branches::Local};
use crate::check_store::model::{self, Selection};
use qoredb_goals::GoalError;
use serde_json::{Value, json};
use std::time::Instant;
use transport::{Host, Peer};

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "service.open",
    "point.remote",
    "range.remote",
    "search.remote",
    "branch.remote",
    "txn.remote_disjoint",
    "txn.remote_conflict",
    "txn.remote_retry",
    "stream.remote",
    "audit.remote_reopen",
];
type Result<T> = std::result::Result<T, GoalError>;

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(why.into())
}

fn ensure(ok: bool, reason: &str) -> Result<()> {
    if !ok {
        return Err(invalid(reason));
    }
    Ok(())
}

fn check<T>(
    r: &mut Run<'_>,
    id: &str,
    message: &str,
    step: impl FnOnce(&mut Run<'_>) -> Result<T>,
) -> Result<T> {
    let result = step(r);
    match &result {
        Ok(_) => r.session.record(id, "service", true, message.into()),
        Err(e) => r.session.fail(id, "service", e.to_string()),
    }
    result
}

fn put(key: &str, text: &str) -> Value {
    json!({"entity":key,"event_time":900,"operation":{"kind":"put","payload":text}})
}

fn expected(main: &Local, sequence: u64, id: &str, edits: Vec<Value>) -> Value {
    let events: Vec<_> = edits
        .into_iter()
        .enumerate()
        .map(|(ordinal, mut m)| {
            m["id"] = json!({"transaction":sequence,"ordinal":ordinal});
            m["predecessor"] = Value::Null;
            m["prior_live"] = Value::Null;
            m
        })
        .collect();
    json!({"store_id":main.store,"sequence":sequence,"request_id":id,"events":events})
}

fn append(client: &mut Peer, main: &Local, seq: u64, id: &str, edits: Vec<Value>) -> Result<()> {
    let receipt =
        client.rpc(json!({"op":"commit","request":{"request_id":id,"mutations":edits}}))?;
    ensure(
        receipt == json!({"store_id":main.store,"sequence":seq,"events":edits.len()}),
        "incorrect remote ACK",
    )
}

struct Decision {
    submit: Value,
    outcome: Value,
}

fn disjoint(a: &mut Peer, b: &mut Peer, main: &Local) -> Result<Decision> {
    let n = main.head();
    let id = "service/order";
    let base = json!({"store_id":main.store,"sequence":n});
    ensure(
        a.rpc(json!({"op":"begin","id":id}))? == base,
        "wrong transaction base",
    )?;
    let read = json!({"op":"tx_point","entity":"/txn/order","selector":"latest"});
    let model = model::replay(&main.plan, n as usize)?;
    let v = model::point(&model, n, "/txn/order", Selection::Latest)?
        .ok_or_else(|| invalid("missing order"))?;
    ensure(
        a.rpc(read.clone())? == model::version_json(&v),
        "wrong transaction input",
    )?;
    append(
        b,
        main,
        n + 1,
        "service/other",
        vec![put("/service/other", "unrelated")],
    )?;
    ensure(
        a.rpc(read)? == model::version_json(&v),
        "interactive snapshot changed",
    )?;
    let mutations = [
        put("/service/order", "sent"),
        put("/service/shipment", "ready"),
    ];
    for m in &mutations {
        ensure(
            a.rpc(json!({"op":"tx_write","mutation":m}))? == true,
            "write not staged",
        )?;
    }
    let prepared = a.rpc(json!({"op":"tx_prepare"}))?;
    let request = json!({"request_id":id,"conditions":[{"kind":"unchanged","entity":"/txn/order"}],"mutations":mutations});
    ensure(
        prepared == json!({"base":base,"request":request}),
        "wrong prepared read set or writes",
    )?;
    ensure(
        b.rpc(json!({"op":"outcome","id":id}))?.is_null(),
        "preparation became a decision",
    )?;
    let submit = json!({"op":"transact","base":base,"request":request});
    let outcome = a.rpc(submit.clone())?;
    ensure(
        outcome
            == json!({"store_id":main.store,"request_id":id,"base":n,"checked_through":n+1,
        "status":"committed","sequence":n+2,"events":2,"conflict":null}),
        "disjoint transaction failed",
    )?;
    Ok(Decision { submit, outcome })
}

fn phantom(a: &mut Peer, b: &mut Peer, main: &Local) -> Result<Value> {
    let n = main.head() + 2;
    let id = "service/phantom";
    let base = a.rpc(json!({"op":"begin","id":id}))?;
    ensure(base["sequence"] == n, "wrong base before phantom")?;
    let read = json!({"op":"tx_range","query":{"prefix":"/service/slot/","contains":"red"}});
    let empty = a.rpc(read.clone())?;
    ensure(
        empty["items"] == json!([]) && empty["cut"] == main.cut(n),
        "range was not initially empty",
    )?;
    append(
        b,
        main,
        n + 1,
        "service/claim",
        vec![put("/service/slot/a", "red")],
    )?;
    let pinned = a.rpc(read)?;
    ensure(
        pinned["items"] == json!([]) && pinned["cut"] == main.cut(n),
        "range did not remain pinned",
    )?;
    a.rpc(json!({"op":"tx_write","mutation":put("/service/unauthorized","no")}))?;
    let outcome = a.rpc(json!({"op":"tx_commit"}))?;
    ensure(
        outcome
            == json!({"store_id":main.store,"request_id":id,"base":n,"checked_through":n+1,
        "status":"conflict","sequence":null,"events":0,"conflict":{"kind":"condition","index":0}}),
        "intervening insert was not a recorded predicate conflict",
    )?;
    Ok(outcome)
}

fn stream(a: &mut Peer, b: &mut Peer, main: &Local) -> Result<Value> {
    let n = main.head() + 3;
    let status = b.rpc(json!({"op":"subscribe","name":"remote","after":n}))?;
    ensure(
        status["head"] == n && status["acknowledged"] == n,
        "wrong initial subscription state",
    )?;
    let poll = json!({"op":"poll","name":"remote","wait_ms":3000,"limits":{"rows":1}});
    let edits = vec![put("/service/a", "one"), put("/service/b", "two")];
    let batch = std::thread::scope(|scope| -> Result<_> {
        let reader = scope.spawn(|| b.rpc(poll.clone()));
        append(a, main, n + 1, "service/live", edits.clone())?;
        reader
            .join()
            .map_err(|_| invalid("remote subscriber panicked"))?
    })?;
    ensure(
        batch["items"] == json!([expected(main, n + 1, "service/live", edits)])
            && batch["after"] == n
            && batch["through"] == n + 1
            && batch["token"].as_str().is_some_and(|s| s.len() == 64)
            && a.rpc(poll)? == batch,
        "partial, lost or changed delivery",
    )?;
    Ok(batch)
}

pub(super) fn exercise(run: &mut Run<'_>, root: &str, views: [&Local; 4]) -> Result<()> {
    let main = views[0];
    let start = Instant::now();
    let (server, mut a, mut b) = check(
        run,
        "service.open",
        "two persistent sessions on the verified restore",
        |r| {
            let server = Host::start(r, root)?;
            let mut a = server.connect()?;
            let mut b = server.connect()?;
            let info = a.rpc(json!({"op":"info"}))?;
            ensure(
                info == b.rpc(json!({"op":"info"}))?
                    && info["store_id"] == json!(main.store)
                    && info["head"] == main.head(),
                "remote store does not match restore",
            )?;
            Ok((server, a, b))
        },
    )?;
    check(
        run,
        "point.remote",
        "point selection across four remote histories",
        |_| reads::points(&mut a, views),
    )?;
    check(
        run,
        "range.remote",
        "effective-time continuation moved between connections",
        |_| reads::changes(&mut a, &mut b, views[1]),
    )?;
    check(
        run,
        "search.remote",
        "indexed and fork ranking agreed with replay",
        |_| reads::search(&mut b, views),
    )?;
    check(
        run,
        "branch.remote",
        "private remote writes and exact outcome lookup",
        |_| reads::private_write(&mut a, &mut b, main),
    )?;
    let success = check(
        run,
        "txn.remote_disjoint",
        "detached intent survived an unrelated write",
        |_| disjoint(&mut a, &mut b, main),
    )?;
    let conflict = check(
        run,
        "txn.remote_conflict",
        "filtered empty read detected a phantom",
        |_| phantom(&mut a, &mut b, main),
    )?;
    check(
        run,
        "txn.remote_retry",
        "reconnected retry and session loss did not duplicate work",
        |_| {
            a.rpc(json!({"op":"begin","id":"service/drop"}))?;
            a.rpc(json!({"op":"tx_write","mutation":put("/service/drop","never")}))?;
            drop(a);
            let mut fresh = server.connect()?;
            ensure(
                fresh.rpc(success.submit.clone())? == success.outcome
                    && fresh.rpc(json!({"op":"outcome","id":"service/phantom"}))? == conflict
                    && fresh
                        .rpc(json!({"op":"outcome","id":"service/drop"}))?
                        .is_null()
                    && fresh.rpc(json!({"op":"info"}))?["head"] == main.head() + 3,
                "incorrect remote retry or abandoned writes",
            )
        },
    )?;
    let mut fresh = server.connect()?;
    let batch = check(
        run,
        "stream.remote",
        "live whole-transaction delivery and stable redelivery",
        |_| stream(&mut fresh, &mut b, main),
    )?;
    check(
        run,
        "audit.remote_reopen",
        "closed service preserved decisions, audit and pending token",
        |r| {
            server.stop()?;
            r.session.meter.record(start.elapsed().as_millis() as u64);
            for result in [&success.outcome, &conflict] {
                let id = result["request_id"]
                    .as_str()
                    .ok_or_else(|| invalid("missing request ID"))?;
                ensure(
                    r.cmd(vec!["outcome".into(), root.into(), id.into()])?.0 == *result,
                    "remote decision changed on reopen",
                )?;
            }
            let n = main.head();
            let audit = r
                .cmd(vec![
                    "audit".into(),
                    root.into(),
                    "--after".into(),
                    n.to_string(),
                ])?
                .0;
            ensure(
                audit["transactions"] == 4
                    && audit["events"] == 6
                    && audit.get("next") == Some(&Value::Null),
                "unexpected remote history suffix",
            )?;
            let feed = r
                .cmd(vec![
                    "feed".into(),
                    root.into(),
                    "--after".into(),
                    n.to_string(),
                    "--envelope".into(),
                ])?
                .0;
            let committed = json!([
                expected(
                    main,
                    n + 1,
                    "service/other",
                    vec![put("/service/other", "unrelated")]
                ),
                expected(
                    main,
                    n + 2,
                    "service/order",
                    vec![
                        put("/service/order", "sent"),
                        put("/service/shipment", "ready")
                    ]
                ),
                expected(
                    main,
                    n + 3,
                    "service/claim",
                    vec![put("/service/slot/a", "red")]
                ),
                expected(
                    main,
                    n + 4,
                    "service/live",
                    vec![put("/service/a", "one"), put("/service/b", "two")]
                ),
            ]);
            ensure(
                feed["items"] == committed && feed.get("next") == Some(&Value::Null),
                "wrong order or bodies after remote writes",
            )?;
            ensure(
                r.cmd(vec!["poll".into(), root.into(), "remote".into()])?.0 == batch,
                "pending page changed on reopen",
            )?;
            let token = batch["token"]
                .as_str()
                .ok_or_else(|| invalid("missing token"))?;
            let ack = r
                .cmd(vec![
                    "ack".into(),
                    root.into(),
                    "remote".into(),
                    token.into(),
                ])?
                .0;
            ensure(
                ack["lag"] == 0 && ack["acknowledged"] == main.head() + 4,
                "remote ACK skipped or duplicated a transaction",
            )
        },
    )?;
    groups::exercise(run, root, main)?;
    maintenance::exercise(run)?;
    partition::exercise(run)?;
    tier::exercise(run)?;
    let fixture = packing::plan::exercise(run)?;
    proof::exercise(run, &fixture)?;
    let reuse = placement::exercise(run)?;
    window::exercise(run, &reuse)?;
    scrub::exercise(run, &reuse)?;
    extent::exercise(run, &reuse)?;
    reflink::exercise(run, &reuse)
}
