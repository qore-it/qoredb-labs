//! Verify checkpoint transitions against the original plan plus one live append.
mod verify;

use super::super::model::{self, Model};
use super::super::plan::{CommitSpec, DocumentSpec, MutationSpec, Op, Plan};
use super::Run;
use super::support::path_string;
use qoredb_goals::GoalError;
use serde_json::json;
use std::path::Path;
use verify::{Batch, poll, refused, status};

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "range.live",
    "stream.create",
    "stream.delivery",
    "stream.replay",
    "stream.backpressure",
    "stream.ack",
    "stream.lag",
    "stream.independent",
    "stream.restore",
    "stream.catch_up",
    "stream.idle",
];

type Result<T> = std::result::Result<T, GoalError>;
const MAIN: &str = "warehouse";
const OTHER: &str = "invoices";

fn ensure(ok: bool, reason: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(GoalError::Invalid(reason.into()))
    }
}

fn append(run: &mut Run<'_>, root: &str, plan: &mut Plan) -> Result<Model> {
    let path = Path::new(&run.session.work).join("stream.ndjson");
    let mut changes = Vec::new();
    let mut spec = Vec::new();
    for (entity, payload) in [("/stream/order", "packed"), ("/stream/shipment", "ready")] {
        changes.push(
            json!({"entity":entity,"event_time":10,"operation":{"kind":"put","payload":payload}}),
        );
        plan.documents.push(DocumentSpec {
            label: entity.into(),
            text: payload.into(),
        });
        spec.push(MutationSpec {
            entity: entity.into(),
            op: Op::Put,
            event_time: Some(10),
            text: None,
            reason: None,
        });
    }
    let request = "stream/growth";
    plan.commits.push(CommitSpec {
        request: request.into(),
        mutations: spec,
    });
    std::fs::write(
        &path,
        serde_json::to_vec(&json!({"request_id":request,"mutations":changes}))?,
    )?;
    let (value, _) = run.cmd(vec!["ingest".into(), root.into(), path_string(&path)?])?;
    let summary = super::support::ingest_summary(&value).map_err(GoalError::Invalid)?;
    ensure(
        summary.committed == 1 && summary.failed == 0 && summary.consistent && summary.complete,
        "live append did not commit",
    )?;
    model::replay(plan, plan.commits.len())
}

fn ack(
    run: &mut Run<'_>,
    root: &str,
    name: &str,
    token: &str,
    start: u64,
    through: u64,
    head: u64,
) -> Result<()> {
    let (value, _) = run.cmd(vec!["ack".into(), root.into(), name.into(), token.into()])?;
    status(run, &value, name, start, through, None, head)
}

fn inspect(
    run: &mut Run<'_>,
    root: &str,
    name: &str,
    start: u64,
    acked: u64,
    pending: Option<u64>,
    head: u64,
) -> Result<()> {
    let (value, _) = run.cmd(vec!["subscription".into(), root.into(), name.into()])?;
    status(run, &value, name, start, acked, pending, head)
}

fn check<T>(
    run: &mut Run<'_>,
    id: &str,
    detail: &str,
    step: impl FnOnce(&mut Run<'_>) -> Result<T>,
) -> Result<T> {
    let group = if id == "range.live" {
        "range"
    } else {
        "stream"
    };
    let result = step(run);
    match &result {
        Ok(_) => run.session.record(id, group, true, detail.into()),
        Err(error) => run.session.fail(id, group, error.to_string()),
    }
    result
}

pub(super) fn exercise(run: &mut Run<'_>, mut plan: Plan) -> Result<Plan> {
    let root = path_string(&run.store)?;
    let restored = path_string(&Path::new(&run.session.work).join("stream-restored"))?;
    let before = model::replay(&plan, plan.commits.len())?;
    let head = before.head;
    let start = run.plan.commits.len() as u64;
    ensure(head == start + 3, "unexpected committed transaction suffix")?;
    check(
        run,
        "range.live",
        "bounded live key pages matched replay",
        |r| verify::range(r, &root, &before),
    )?;
    check(
        run,
        "stream.create",
        "two independent durable subscriptions",
        |r| {
            for name in [MAIN, OTHER] {
                let (status_row, _) = r.cmd(vec![
                    "subscribe".into(),
                    root.clone(),
                    name.into(),
                    format!("--after={start}"),
                ])?;
                status(r, &status_row, name, start, start, None, head)?;
            }
            Ok(())
        },
    )?;
    let first = check(
        run,
        "stream.delivery",
        "two positions, including the complete order and shipment",
        |r| {
            let page = poll(r, &root, MAIN, 2, &before, start, start + 2)?;
            inspect(r, &root, MAIN, start, start, Some(start + 2), head)?;
            Ok(page)
        },
    )?;
    check(run, "stream.replay", "same page and token on reopen", |r| {
        let retried = poll(r, &root, MAIN, 10, &before, start, start + 2)?;
        ensure(retried.value == first.value, "redelivery changed")
    })?;
    check(
        run,
        "stream.backpressure",
        "undersized requests and wrong ACK refused",
        |r| {
            for flag in ["--rows=1", "--bytes=1", "--examined=1"] {
                refused(
                    r,
                    vec!["poll".into(), root.clone(), MAIN.into(), flag.into()],
                    "limit exceeded",
                )?;
            }
            refused(
                r,
                vec!["ack".into(), root.clone(), MAIN.into(), "0".repeat(64)],
                "outstanding delivery",
            )?;
            inspect(r, &root, MAIN, start, start, Some(start + 2), head)
        },
    )?;
    check(
        run,
        "stream.ack",
        "ACK retry kept the same checkpoint",
        |r| {
            ack(r, &root, MAIN, &first.token, start, start + 2, head)?;
            ack(r, &root, MAIN, &first.token, start, start + 2, head)
        },
    )?;
    let (grown, pending): (Model, Batch) = check(
        run,
        "stream.lag",
        "append did not expand the pending batch",
        |r| {
            let pending = poll(r, &root, MAIN, 10, &before, start + 2, head)?;
            let grown = append(r, &root, &mut plan)?;
            let repeated = poll(r, &root, MAIN, 10, &before, start + 2, head)?;
            ensure(
                repeated.value == pending.value,
                "pending page changed across append",
            )?;
            let (duplicate, _) = r.cmd(vec![
                "ack".into(),
                root.clone(),
                MAIN.into(),
                first.token.clone(),
            ])?;
            status(
                r,
                &duplicate,
                MAIN,
                start,
                start + 2,
                Some(head),
                grown.head,
            )?;
            Ok((grown, pending))
        },
    )?;
    check(
        run,
        "stream.independent",
        "one consumer caught up without moving the other",
        |r| {
            let page = poll(r, &root, OTHER, 10, &grown, start, grown.head)?;
            refused(
                r,
                vec!["ack".into(), root.clone(), MAIN.into(), page.token.clone()],
                "outstanding delivery",
            )?;
            ack(r, &root, OTHER, &page.token, start, grown.head, grown.head)?;
            inspect(r, &root, MAIN, start, start + 2, Some(head), grown.head)
        },
    )?;
    check(
        run,
        "stream.restore",
        "restored backlog and exact outstanding delivery",
        |r| {
            verify::backup(r, &root, &restored, &grown)?;
            inspect(r, &restored, OTHER, start, grown.head, None, grown.head)?;
            inspect(r, &restored, MAIN, start, start + 2, Some(head), grown.head)?;
            let again = poll(r, &restored, MAIN, 10, &before, start + 2, head)?;
            ensure(
                again.value == pending.value,
                "lost pending delivery on restore",
            )
        },
    )?;
    check(
        run,
        "stream.catch_up",
        "replayed then consumed live transaction without a gap",
        |r| {
            ack(r, &restored, MAIN, &pending.token, start, head, grown.head)?;
            let live = poll(r, &restored, MAIN, 10, &grown, head, grown.head)?;
            refused(
                r,
                vec![
                    "ack".into(),
                    restored.clone(),
                    MAIN.into(),
                    first.token.clone(),
                ],
                "outstanding delivery",
            )?;
            ack(
                r,
                &restored,
                MAIN,
                &live.token,
                start,
                grown.head,
                grown.head,
            )
        },
    )?;
    check(
        run,
        "stream.idle",
        "caught up; no subscription metadata on the feed",
        |r| {
            poll(r, &restored, MAIN, 1, &grown, grown.head, grown.head)?;
            inspect(r, &restored, MAIN, start, grown.head, None, grown.head)?;
            let (page, _) = r.cmd(vec![
                "feed".into(),
                restored,
                "--envelope".into(),
                "--rows=64".into(),
            ])?;
            let page = super::support::feed_page(&page).map_err(GoalError::Invalid)?;
            let expected = grown
                .transactions
                .iter()
                .map(|t| super::support::expected_transaction(&grown, t, &r.store_id))
                .collect::<Vec<_>>();
            ensure(
                page.items == expected && page.next.is_none(),
                "subscription bookkeeping leaked into history",
            )
        },
    )?;
    Ok(plan)
}
