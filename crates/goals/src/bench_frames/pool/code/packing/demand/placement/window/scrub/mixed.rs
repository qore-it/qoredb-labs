//! Mixed demand, guarded outcomes and durable streams on one live coded copy.
//!
//! The seed keeps its original main history and external prefix. One writer
//! appends bounded positions while a second client reads old points; a durable
//! subscription, a guarded conflict and a by-reference fork then have to
//! survive a cold rebind of the same copy.
use crate::bench_frames::pool::Trial;
use crate::bench_frames::pool::code::packing::history::History;
use crate::bench_server::matched::{Result, ensure, micros};
use crate::bench_server::process::Service;
use crate::bench_server::protocol::{BranchCut, Connection, StoreId};
use crate::bench_server::report::summarize;
use answers::{
    at, cut, expect_at, expect_delivery, expect_point, expect_range, expect_search, expect_status,
    poll, token,
};
use plan::{
    Branch, Fork, Growth, Outcomes, Pending, Plan, Reader, Replay, Seed, Stream, Witness, build,
    replay,
};
use qoredb_goals::GoalError;
use records::{Corpus, TOKENS, WireTx, value};
use serde_json::{Value, json};
use std::sync::Barrier;
use std::time::Instant;

mod answers;
mod plan;
mod records;
mod verify;

pub(in crate::bench_frames::pool::code::packing) use verify::verify;

const NAME: &str = "mixed-stream";
const FORK: &str = "mixed-fork";
const READ_LIMIT: usize = 64;

pub(super) fn exercise(
    t: &Trial<'_>,
    h: &History,
    server: &Service,
    c: &mut Connection,
) -> Result<Value> {
    let store = t.id;
    let n = h.writes.len() as u64;
    ensure(
        n as usize == t.case.plan.total_commits() && n > 1 && h.keys >= 2,
        "mixed work needs the whole generated history and two keys",
    )?;
    ensure(
        t.inv.transactions <= n,
        "the sealed prefix exceeds the active main history",
    )?;
    let info = c.info()?;
    let sealed = c.call(json!({"op":"partitions"}))?;
    ensure(
        info.store_id == store
            && info.head == n
            && info.events == n
            && c.pin(None)? == cut(store, n)
            && at(&sealed, "store_id")? == &json!(store)
            && at(&sealed, "head")? == &json!(n)
            && at(&sealed, "through")? == &json!(t.inv.transactions),
        "mixed work did not start on the generated main head",
    )?;

    let target = "record/0";
    ensure(
        (0..n).any(|i| h.writes[i as usize].mutations[0].entity == target),
        "generated history lacks the revision target",
    )?;
    let plan = build(n, target);
    let seeded = Corpus::seeded(store, &h.writes);
    let (corpus, applied) = replay(&seeded, &plan);
    let events: Vec<WireTx> = plan
        .main
        .iter()
        .zip(&applied)
        .map(|(commit, landed)| WireTx::of(store, commit, landed))
        .collect();
    let grown = n + plan.main.len() as u64;

    expect_status(
        &c.call(json!({"op":"subscribe","name":NAME,"after":n}))?,
        NAME,
        store,
        n,
        n,
        None,
        n,
    )?;

    // One writer and one historical reader against the same live copy.
    let (mut writer, reader) = round(t, h, server, c, &plan)?;
    ensure(
        c.pin(Some(n + 2))? == cut(store, n + 2),
        "the staged cut moved before the guarded pair",
    )?;

    let start = Instant::now();
    let ack = c.commit(&plan.main[2].request())?;
    writer.push(micros(start));
    ensure(
        ack.store_id == store && ack.sequence == n + 3 && ack.events == 2,
        "the atomic two-event put changed its position",
    )?;

    let conflict = json!({
        "request_id": "mixed/conflict",
        "conditions": [{"kind":"absent","entity":"/mixed/pair/a"}],
        "mutations": [{"entity":"/mixed/pair/a","event_time":null,
            "operation":{"kind":"put","payload":"mixed conflict probe"}}],
    });
    let submit = json!({"op":"transact","base":{"store_id":store,"sequence":n + 2},
        "request":conflict});
    let refused = json!({"store_id":store,"request_id":"mixed/conflict","base":n + 2,
        "checked_through":n + 3,"status":"conflict","sequence":null,"events":0,
        "conflict":{"kind":"condition","index":0}});
    ensure(
        c.call(submit.clone())? == refused,
        "an intervening insert was not a recorded predicate conflict",
    )?;
    ensure(
        c.call(submit)? == refused
            && c.call(json!({"op":"outcome","id":"mixed/conflict"}))? == refused,
        "the exact guard retry or the stored decision changed",
    )?;

    let guard = plan.main[3].request();
    let accepted = json!({"store_id":store,"request_id":"mixed/guarded","base":n + 3,
        "checked_through":n + 3,"status":"committed","sequence":n + 4,"events":1,
        "conflict":null});
    let guard_reply = c.call(
        json!({"op":"transact","base":{"store_id":store,"sequence":n + 3},
        "request":{"request_id":guard.request_id,
            "conditions":[{"kind":"head"},{"kind":"unchanged","entity":target}],
            "mutations":guard.mutations}}),
    )?;
    ensure(
        guard_reply == accepted,
        "the head and unchanged-key guard did not commit on the current head",
    )?;

    let replay = n - 1;
    let receipt = c.commit(&h.writes[replay as usize])?;
    ensure(
        receipt.store_id == store && receipt.sequence == replay + 1 && receipt.events == 1,
        "an exact retry of the original history created a new position",
    )?;
    let head = c.pin(None)?;
    ensure(
        head == cut(store, grown),
        "an exact retry or the guard advanced the generated head",
    )?;

    // Historical pins survive growth, including the one overwritten key.
    let old = expect_point(c, &seeded, store, n, target)?;
    ensure(
        old != expect_at(c, &corpus, &head, target)?
            && c.call(
                json!({"op":"point","cut":cut(store, n),"entity":"/mixed/one",
                "selector":"latest"}),
            )? == Value::Null,
        "a new position changed the seeded cut of an old key",
    )?;
    for entity in [
        "/mixed/one",
        "/mixed/pair/a",
        "/mixed/pair/b",
        "/mixed/guarded",
    ] {
        expect_at(c, &corpus, &head, entity)?;
    }

    let range = expect_range(c, &corpus, &head, "record/")?;
    let search = expect_search(c, &corpus, &head, "main", TOKENS[0])?;
    ensure(
        search.hits >= 2 && search.rank.len() as u64 == search.hits,
        "the ranked scan did not predict at least two distinct hits",
    )?;

    // A fork of the grown cut carries exactly one branch-only version.
    let fork = c.call(json!({"op":"fork","name":FORK,"base":head}))?;
    let id: StoreId = serde_json::from_value(at(&fork, "branch_id")?.clone())?;
    ensure(
        at(&fork, "name")? == &json!(FORK)
            && at(&fork, "store_id")? == &json!(store)
            && at(&fork, "parent")? == &json!(head)
            && at(&fork, "head")? == &json!(grown)
            && at(&fork, "own_events")? == &json!(0)
            && id != store,
        "the fork did not copy the grown main cut by reference",
    )?;
    let base = BranchCut {
        store_id: store,
        branch: FORK.into(),
        branch_id: id,
        sequence: grown,
    };
    let branch_request = plan.fork.request();
    let outcome = c.call(json!({"op":"branch_transact","base":base,
        "request":{"request_id":branch_request.request_id,"conditions":[],
            "mutations":branch_request.mutations}}))?;
    ensure(
        at(&outcome, "branch")? == &json!(FORK)
            && at(&outcome, "branch_id")? == &json!(id)
            && at(&outcome, "store_id")? == &json!(store)
            && at(&outcome, "base")? == &json!(grown)
            && at(&outcome, "status")? == &json!("committed")
            && at(&outcome, "sequence")? == &json!(grown + 1)
            && at(&outcome, "events")? == &json!(1),
        "the branch-only version was not committed on its own lineage",
    )?;
    let mut forked = corpus.clone();
    forked.apply(&plan.fork, (FORK, id));
    let branch_cut = BranchCut {
        sequence: grown + 1,
        ..base.clone()
    };
    ensure(
        c.call(json!({"op":"pin","branch":FORK}))? == value(&branch_cut)?,
        "the branch head does not follow its own commit",
    )?;
    let point = expect_at(c, &forked, &branch_cut, "/mixed/branch")?;
    let absent = c.call(json!({"op":"point","cut":head,"entity":"/mixed/branch",
        "selector":"latest"}))?
        == Value::Null;
    ensure(absent, "the branch write reached main")?;
    let branch_range = expect_range(c, &forked, &branch_cut, "/mixed/")?;
    let branch_search = expect_search(c, &forked, &branch_cut, FORK, TOKENS[2])?;
    ensure(
        branch_search.hits == 1 && branch_range.rows == 5,
        "the branch view did not expose exactly one branch-only version",
    )?;

    // Two new positions plus a stable, unacknowledged redelivery.
    let first = poll(c, NAME, 1)?;
    let first_token = token(&first)?;
    expect_delivery(
        &first,
        NAME,
        store,
        grown,
        n,
        &events[..1],
        Some(&first_token),
    )?;
    ensure(
        poll(c, NAME, 1)? == first,
        "an unacknowledged page was not redelivered identically",
    )?;
    expect_status(
        &c.call(json!({"op":"ack","name":NAME,"token":first_token}))?,
        NAME,
        store,
        n,
        n + 1,
        None,
        grown,
    )?;
    let second = poll(c, NAME, 1)?;
    let pending = token(&second)?;
    expect_delivery(
        &second,
        NAME,
        store,
        grown,
        n + 1,
        &events[1..2],
        Some(&pending),
    )?;
    ensure(
        poll(c, NAME, 1)? == second,
        "the outstanding page changed before it was acknowledged",
    )?;

    value(&Witness {
        seed: Seed {
            store,
            head: n,
            events: n,
            sealed: t.inv.transactions,
            keys: h.keys,
        },
        growth: Growth {
            before: n,
            after: grown,
            commits: plan.main.len() as u64,
            events: events.iter().map(|tx| tx.events.len() as u64).sum(),
            plan: plan.main.clone(),
        },
        writer: summarize("commit", &writer),
        reader,
        conflict: refused,
        guard: guard_reply,
        replay: Replay {
            request_id: h.writes[replay as usize].request_id.clone(),
            sequence: replay + 1,
        },
        range,
        search,
        fork: Fork {
            name: FORK.into(),
            id,
            base,
            sequence: grown + 1,
            commit: plan.fork,
            outcome,
        },
        branch: Branch {
            point,
            absent_on_main: absent,
            range: branch_range,
            search: branch_search,
        },
        stream: Stream {
            name: NAME.into(),
            started: n,
            pages: 2,
            pending: Pending {
                after: n + 1,
                through: n + 2,
                head: grown,
                token: pending,
                requests: vec![plan.main[1].request_id.clone()],
            },
            acknowledged: n + 1,
            lag: 3,
        },
        outcomes: Outcomes {
            committed: 4,
            conflict: 1,
            duplicate: 2,
        },
    })
}

fn round(
    t: &Trial<'_>,
    h: &History,
    server: &Service,
    c: &mut Connection,
    plan: &Plan,
) -> Result<(Vec<u64>, Reader)> {
    let store = t.id;
    let deadline = t.case.deadline;
    let gate = Barrier::new(2);
    let mut reader = Connection::connect(server.socket(), deadline)?;
    let (spans, commits) = std::thread::scope(|scope| -> Result<_> {
        let task = scope.spawn(|| -> Result<Vec<(Instant, Instant)>> {
            gate.wait();
            let mut spans = Vec::with_capacity(READ_LIMIT);
            for i in 0..READ_LIMIT {
                ensure(Instant::now() < deadline, "the historical reader deadline")?;
                let index = (i * 7 + 1) % t.inv.transactions as usize;
                let (a, b, _) = h.timed_point(&mut reader, store, index)?;
                spans.push((a, b));
            }
            Ok(spans)
        });
        gate.wait();
        let mut commits = Vec::new();
        for commit in &plan.main[..2] {
            let start = Instant::now();
            let ack = c.commit(&commit.request())?;
            let end = Instant::now();
            ensure(
                ack.store_id == store
                    && ack.sequence == commit.sequence
                    && usize::from(ack.events) == commit.events.len(),
                "an autonomous commit changed its generated position",
            )?;
            commits.push((start, end));
        }
        let spans = task
            .join()
            .map_err(|_| GoalError::Invalid("the historical reader panicked".into()))??;
        Ok((spans, commits))
    })?;
    fn micro(span: &(Instant, Instant)) -> u64 {
        u64::try_from(span.1.duration_since(span.0).as_micros()).unwrap_or(u64::MAX)
    }
    let overlaps = spans
        .iter()
        .filter(|(a, b)| commits.iter().any(|(x, y)| a < y && x < b))
        .count() as u64;
    ensure(
        overlaps > 0 && !spans.is_empty(),
        "no historical point overlapped a concurrent main commit",
    )?;
    let latency: Vec<u64> = spans.iter().map(micro).collect();
    Ok((
        commits.iter().map(micro).collect(),
        Reader {
            points: spans.len() as u64,
            overlaps,
            latency: summarize("point", &latency),
        },
    ))
}
