//! Verify metadata-only forks against independent, fully materialized histories.
mod local;
mod restore;

use super::super::model::Selection;
use super::super::plan::{MutationSpec, Op, Plan};
use super::Run;
use super::support::{self, path_string};
pub(super) use local::Local;
use qoredb_goals::GoalError;
use serde_json::json;
use std::path::Path;

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "branch.fork",
    "branch.snapshot",
    "branch.diverge",
    "branch.retry",
    "branch.temporal",
    "branch.search",
    "branch.replay",
    "branch.nested",
    "branch.restore",
];

const KEY: &str = "/branch/item";
const ORDER: &str = "/txn/order";
const GROWTH: &str = "/branch/main";
const HIDDEN: &str = "/stream/order";
type Result<T> = std::result::Result<T, GoalError>;

fn ensure(ok: bool, why: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(GoalError::Invalid(why.to_owned()))
    }
}

fn put(key: &str, text: &str, time: i64) -> MutationSpec {
    MutationSpec {
        entity: key.into(),
        op: Op::Put,
        event_time: Some(time),
        text: Some(text.into()),
        reason: None,
    }
}

fn check<T>(
    r: &mut Run<'_>,
    id: &str,
    message: &str,
    step: impl FnOnce(&mut Run<'_>) -> Result<T>,
) -> Result<T> {
    let result = step(r);
    match &result {
        Ok(_) => r.session.record(id, "branches", true, message.into()),
        Err(e) => r.session.fail(id, "branches", e.to_string()),
    }
    result
}

fn grow_main(r: &mut Run<'_>, root: &str, main: &mut Local) -> Result<()> {
    let edits = vec![
        put(GROWTH, "qzbranch main", 700),
        put(ORDER, "replaced on main", 701),
    ];
    let path = Path::new(&r.session.work).join("main-growth.ndjson");
    let id = "branch/growth";
    let body =
        json!({"request_id":id,"mutations":edits.iter().map(local::mutation).collect::<Vec<_>>()});
    std::fs::write(&path, serde_json::to_vec(&body)?)?;
    let response = r
        .cmd(vec!["ingest".into(), root.into(), path_string(&path)?])?
        .0;
    let summary = support::ingest_summary(&response).map_err(GoalError::Invalid)?;
    ensure(
        summary.consistent
            && summary.complete
            && summary.committed == 1
            && summary.failed == 0
            && summary.head_after == main.head() + 1,
        "intervening main write failed",
    )?;
    main.append(id, edits, json!({"main":main.head()+1,"serial":0}));
    Ok(())
}

pub(super) fn exercise(run: &mut Run<'_>, plan: Plan) -> Result<()> {
    let root = path_string(&run.store)?;
    let mut main = Local::main(plan, run.store_id);
    let h = main.head();
    let base = h - 1;
    let order = |serial: u64| json!({"main":h+1,"serial":serial});
    let mut alpha = check(
        run,
        "branch.fork",
        "forked the previous cut without copying ancestor frames",
        |r| {
            let alpha = main.fork(r, "alpha", base, json!({"main":h,"serial":1}))?;
            let listing = r.cmd(vec!["branches".into(), root.clone()])?.0;
            ensure(
                listing["inventory"]["named_branches"] == 1
                    && listing["inventory"]["branch_transactions"] == 0
                    && listing["inventory"]["logical_payload_bytes"].as_u64()
                        == r.session.store_logical_bytes,
                "fork inflated the logical inventory",
            )?;
            Ok(alpha)
        },
    )?;
    check(
        run,
        "branch.snapshot",
        "main changed while the inherited prefix stayed fixed",
        |r| {
            grow_main(r, &root, &mut main)?;
            let pin = r
                .cmd(vec!["pin".into(), root.clone(), "--branch=alpha".into()])?
                .0;
            ensure(pin == alpha.cut(base), "fork moved with main")?;
            for key in [ORDER, HIDDEN, GROWTH] {
                alpha.point(r, &root, base, key, Selection::Latest)?;
                main.point(r, &root, main.head(), key, Selection::Latest)?;
            }
            alpha.verify(r, &root)
        },
    )?;
    let mut receipts = Vec::new();
    let beta = check(
        run,
        "branch.diverge",
        "same request and position, distinct owners, values and deletion",
        |r| {
            let condition = json!([{"kind":"absent","entity":GROWTH}]);
            let delete = MutationSpec {
                entity: ORDER.into(),
                op: Op::Delete,
                event_time: Some(100),
                text: None,
                reason: Some("private".into()),
            };
            receipts.push(alpha.write(
                r,
                "branch/shared",
                vec![put(KEY, "qzbranch red", 500), delete],
                condition.clone(),
                order(2),
                false,
            )?);
            let mut beta = main.fork(r, "beta", base, order(3))?;
            ensure(alpha.id != beta.id, "siblings have the same identity")?;
            receipts.push(beta.write(
                r,
                "branch/shared",
                vec![put(KEY, "qzbranch blue", 500)],
                condition,
                order(4),
                false,
            )?);
            for branch in [&alpha, &beta, &main] {
                branch.point(r, &root, h, KEY, Selection::Latest)?;
                branch.point(r, &root, h, ORDER, Selection::Latest)?;
            }
            alpha.history(r, &root, ORDER)?;
            Ok(beta)
        },
    )?;
    check(
        run,
        "branch.retry",
        "both sibling receipts and a stale-read conflict replayed exactly",
        |r| {
            receipts.push(alpha.write(
                r,
                "branch/refused",
                vec![put(ORDER, "no", 600)],
                json!([{"kind":"unchanged","entity":KEY}]),
                order(5),
                true,
            )?);
            for receipt in &receipts {
                receipt.submit(r, &root)?;
                receipt.lookup(r, &root)?;
            }
            let unknown = r
                .cmd(vec!["outcome".into(), root.clone(), "branch/shared".into()])?
                .0;
            ensure(unknown.is_null(), "branch receipt visible on main")
        },
    )?;
    check(
        run,
        "branch.temporal",
        "late correction and effective-time tie resolved on the selected branch",
        |r| {
            for (serial, id, text, time) in [
                (6, "branch/tie", "qzbranch tie tie", 500),
                (7, "branch/late", "backdated", 400),
            ] {
                receipts.push(alpha.write(
                    r,
                    id,
                    vec![put(KEY, text, time)],
                    json!([]),
                    order(serial),
                    false,
                )?);
            }
            for selector in [
                Selection::Latest,
                Selection::Oldest,
                Selection::EventTime(500),
                Selection::EventTime(499),
                Selection::EventTime(399),
            ] {
                alpha.point(r, &root, alpha.head(), KEY, selector)?;
            }
            alpha.history(r, &root, KEY)
        },
    )?;
    check(
        run,
        "branch.search",
        "exact corpus, ranking and matched version IDs on each lineage",
        |r| {
            for at in [base, h, alpha.head()] {
                alpha.search(r, &root, at, Selection::Latest)?;
            }
            alpha.search(r, &root, alpha.head(), Selection::All)?;
            alpha.search(r, &root, alpha.head(), Selection::EventTime(500))?;
            beta.search(r, &root, beta.head(), Selection::Latest)?;
            main.search(r, &root, main.head(), Selection::Latest)
        },
    )?;
    check(
        run,
        "branch.replay",
        "whole transactions, order, live ranges and audit matched independent replay",
        |r| {
            for branch in [&main, &alpha, &beta] {
                branch.verify(r, &root)?;
            }
            Ok(())
        },
    )?;
    let nested = check(
        run,
        "branch.nested",
        "nested fork restored a deleted key without changing its parent",
        |r| {
            let mut nested = alpha.fork(r, "nested", alpha.head() - 1, order(8))?;
            ensure(nested.id != beta.id, "nested fork reused another identity")?;
            nested.point(r, &root, nested.head(), KEY, Selection::Latest)?;
            let restore = MutationSpec {
                op: Op::Restore,
                ..put(ORDER, "qzbranch renewed", 801)
            };
            receipts.push(nested.write(
                r,
                "branch/renew",
                vec![restore],
                json!([]),
                order(9),
                false,
            )?);
            nested.history(r, &root, ORDER)?;
            alpha.point(r, &root, alpha.head(), ORDER, Selection::Latest)?;
            nested.verify(r, &root)?;
            Ok(nested)
        },
    )?;
    let restored = check(
        run,
        "branch.restore",
        "restored pins, inventories, search, receipts and main consumers",
        |r| restore::verify(r, &root, [&main, &alpha, &beta, &nested], &receipts),
    )?;
    let views = [&main, &alpha, &beta, &nested];
    super::ranges::exercise(run, &root, &restored, views)?;
    super::service::exercise(run, &restored, views)
}
