//! Compare the operator's temporal pages with replay, not other operator reads.
mod probe;

use super::super::model::{Selection, VersionId};
use super::{Run, branches::Local};
use probe::{Probe, View};
use qoredb_goals::GoalError;

type Result<T> = std::result::Result<T, GoalError>;

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "range.selectors",
    "range.effective",
    "range.recorded_changes",
    "range.event_changes",
    "range.filters",
    "range.forks",
    "range.pagination",
    "range.cursor_binding",
    "range.restore",
    "range.seek_work",
];

fn ensure(ok: bool, reason: &str) -> Result<()> {
    if !ok {
        return Err(GoalError::Invalid(reason.into()));
    }
    Ok(())
}

fn check(
    run: &mut Run<'_>,
    id: &str,
    detail: &str,
    step: impl FnOnce(&mut Run<'_>) -> Result<()>,
) -> Result<()> {
    let result = step(run);
    match &result {
        Ok(()) => run.session.record(id, "ranges", true, detail.into()),
        Err(e) => run.session.fail(id, "ranges", e.to_string()),
    }
    result
}

pub(super) fn exercise(
    run: &mut Run<'_>,
    root: &str,
    copy: &str,
    [main, alpha, beta, nested]: [&Local; 4],
) -> Result<()> {
    use Selection::{All, EventTime, Exact, Latest, Oldest};
    use View::{Effective, Recorded, Select};
    let first = alpha.inherited + 1;
    let key = "/branch/item";
    let order = "/txn/order";
    check(
        run,
        "range.selectors",
        "all plan cuts and selectors matched replay",
        |r| {
            let mut requests = vec![
                (0, Latest),
                (main.head(), Latest),
                (main.head(), Oldest),
                (main.head(), All),
            ];
            for q in r.prepared.values() {
                if !requests.contains(&(q.cut, q.selection)) {
                    requests.push((q.cut, q.selection));
                }
            }
            for (at, selector) in requests {
                Probe::new(main, Select(selector)).at(at).read(r, root)?;
            }
            let marker = Exact(VersionId {
                transaction: first,
                ordinal: 1,
            });
            for at in [first - 1, first] {
                let q = Probe::new(alpha, Select(marker)).at(at);
                q.read(r, root)?;
                q.kind("any").read(r, root)?;
            }
            Ok(())
        },
    )?;
    check(
        run,
        "range.effective",
        "late versions, untimed events and ties at pinned cuts",
        |r| {
            for at in [first, first + 1, alpha.head()] {
                for time in [399, 400, 499, 500] {
                    Probe::new(alpha, Select(EventTime(time)))
                        .at(at)
                        .prefix(key)
                        .read(r, root)?;
                }
            }
            for local in [main, alpha, nested] {
                Probe::new(local, Select(EventTime(i64::MAX)))
                    .kind("any")
                    .read(r, root)?;
            }
            Ok(())
        },
    )?;
    check(
        run,
        "range.recorded_changes",
        "half-open recorded windows intersected the selected lineage",
        |r| {
            for local in [main, alpha, nested] {
                for (lo, hi) in [(1, first), (first, first + 1), (first + 1, first + 4)] {
                    Probe::new(local, Recorded(lo, hi)).read(r, root)?;
                }
            }
            Probe::new(alpha, Recorded(first, first + 4))
                .at(first)
                .read(r, root)?;
            Ok(())
        },
    )?;
    check(
        run,
        "range.event_changes",
        "effective windows ordered late changes and ties, excluding untimed events",
        |r| {
            for (lo, hi) in [
                (i64::MIN, 100),
                (100, 400),
                (400, 500),
                (500, 501),
                (400, 501),
            ] {
                Probe::new(alpha, Effective(lo, hi))
                    .pages(1, 2)
                    .read(r, root)?;
            }
            Probe::new(main, Effective(10, 701)).read(r, root)?;
            Ok(())
        },
    )?;
    check(
        run,
        "range.filters",
        "filtering did not resurrect old values or search deletion reasons",
        |r| {
            for s in [Latest, Oldest, All, EventTime(500)] {
                Probe::new(alpha, Select(s))
                    .prefix(key)
                    .contains("red")
                    .read(r, root)?;
                Probe::new(alpha, Select(s))
                    .bounds("/txn/order", "/txn/other")
                    .contains("qztxn")
                    .read(r, root)?;
            }
            Probe::new(alpha, Select(All))
                .prefix(order)
                .contains("private")
                .read(r, root)?;
            for k in ["any", "live", "delete", "put", "restore"] {
                Probe::new(nested, Select(All))
                    .prefix(order)
                    .kind(k)
                    .read(r, root)?;
            }
            Probe::new(alpha, Select(Latest))
                .prefix(order)
                .kind("delete")
                .read(r, root)?;
            Probe::new(nested, Effective(801, 802))
                .prefix(order)
                .kind("restore")
                .contains("renewed")
                .read(r, root)?;
            Ok(())
        },
    )?;
    check(
        run,
        "range.forks",
        "equal positions on siblings preserved owners and ancestry",
        |r| {
            for local in [main, alpha, beta, nested] {
                Probe::new(
                    local,
                    Select(Exact(VersionId {
                        transaction: first,
                        ordinal: 0,
                    })),
                )
                .read(r, root)?;
                Probe::new(local, Select(All))
                    .bounds("/branch/", "/txn0")
                    .read(r, root)?;
            }
            Ok(())
        },
    )?;
    check(
        run,
        "range.pagination",
        "empty pages advanced and an earlier cut stayed fixed without repeating --at",
        |r| {
            let sparse = Probe::new(alpha, Select(All))
                .at(first + 1)
                .prefix(key)
                .contains("tie")
                .pages(1, 1)
                .read(r, root)?;
            ensure(
                sparse.pages >= 2 && sparse.empty_pages >= 1 && sparse.items == 1,
                "sparse page or continuation not exercised",
            )?;
            Probe::new(main, Select(Latest))
                .at(main.head() - 1)
                .prefix("/txn/")
                .pages(1, 1)
                .read(r, root)?;
            Probe::new(alpha, Effective(400, 501))
                .prefix(key)
                .pages(1, 1)
                .read(r, root)?;
            Probe::new(nested, Recorded(1, nested.head() + 1))
                .prefix(order)
                .pages(1, 1)
                .read(r, root)?;
            Ok(())
        },
    )?;
    check(
        run,
        "range.cursor_binding",
        "changed branch, cut, filters, selector and undersized budgets refused",
        |r| {
            let q = Probe::new(alpha, Select(All)).at(first).pages(1, 1);
            let cursor = q.read(r, root)?.token()?;
            for changed in [
                q.at(first - 1),
                q.prefix("/txn/"),
                q.contains("tie"),
                q.kind("put"),
                Probe::new(beta, Select(All)).at(first),
                Probe::new(alpha, Select(Oldest)).at(first),
            ] {
                let mut args = changed.args(root);
                args.push(format!("--at={}", changed.cut));
                args.push(format!("--cursor={cursor}"));
                r.refused(args, "cursor")?;
            }
            let mut args = q.args(root);
            args.push("--bytes=1".into());
            r.refused(args, "limit exceeded")
        },
    )?;
    check(
        run,
        "range.restore",
        "continued source cursors against byte-verified backup after reopen",
        |r| {
            for local in [main, alpha, nested] {
                Probe::new(local, Select(All))
                    .pages(2, 3)
                    .continue_on(r, root, copy)?;
            }
            Probe::new(alpha, Effective(400, 501))
                .prefix(key)
                .pages(1, 1)
                .continue_on(r, root, copy)?;
            Ok(())
        },
    )?;
    check(
        run,
        "range.seek_work",
        "one selected frame for a version chain or two keys written together",
        |r| {
            let timed = main
                .plan
                .commits
                .iter()
                .flat_map(|group| &group.mutations)
                .filter(|m| m.event_time.is_some())
                .count();
            let expected = serde_json::json!({"through":main.head(),"head":main.head(),"timed":timed,"complete":true});
            for path in [root, copy] {
                let status = r
                    .cmd(vec![
                        "index".into(),
                        path.into(),
                        "--time".into(),
                        "--status".into(),
                    ])?
                    .0;
                ensure(
                    status == expected,
                    "event-time coverage differs from replay",
                )?;
            }
            let shipment = Probe::new(main, Select(EventTime(10)));
            let one = shipment.prefix("/stream/order").read(r, root)?;
            let pair = shipment.prefix("/stream/").read(r, root)?;
            ensure(
                one.items == 1 && pair.items == 2 && one.decoded_bytes == pair.decoded_bytes,
                "two adjacent keys from the same transaction were decoded separately",
            )?;
            let history = Probe::new(alpha, Select(All)).prefix(key).read(r, root)?;
            let state = Probe::new(alpha, Select(EventTime(500)))
                .prefix(key)
                .read(r, root)?;
            ensure(
                history.items == 3
                    && state.items == 1
                    && state.decoded_bytes > 0
                    && state.decoded_bytes < history.decoded_bytes,
                "effective seek did not avoid decoding the full version chain",
            )
        },
    )
}
