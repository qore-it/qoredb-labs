//! The size-only and demand-weighted decisions, their exact counters and the
//! real point reads that show which version stayed independent.
use super::super::super::{Peer, Result, Run, ensure, invalid};
use super::answers::{self, Answers};
use super::control::Control;
use super::first::First;
use super::fixture::{self, Fixture, Won};
use crate::bench_server::protocol::{
    FRAME_PACKING_ADAPTIVE, FRAME_PACKING_PLANNED, TIER_READ_FRAME,
};
use crate::check_store::packing_plan::{CANDIDATES, CAPACITY, HITS, Mode, Plan, ROWS, THROUGH};
use serde_json::json;

pub(super) struct Decision {
    pub plan: Plan,
    pub plan_after: Plan,
    pub lengths: [u64; ROWS],
    pub middle_spans: u64,
    pub last_spans: Option<u64>,
    pub answers: Answers,
}

fn answers_match(fixture: &Fixture, peer: &mut Peer, at: u64) -> Result<()> {
    let wanted = answers::expected(&fixture.view, at)?;
    ensure(
        peer.rpc(answers::question(fixture, at))? == wanted,
        "a pinned plan answer differs from replay",
    )
}

fn open(
    run: &Run<'_>,
    fixture: &Fixture,
    slot: usize,
    mode: &str,
    log: &str,
) -> Result<super::super::super::Host> {
    let server = fixture::host(
        run,
        [&fixture.planned, &fixture.adaptive, &fixture.cold][slot],
        fixture.store,
        Some(&fixture.dirs[slot + 3]),
        mode,
        Some(TIER_READ_FRAME),
        log,
    )?;
    ensure(
        server.ready().frame_packing.as_deref() == Some(mode),
        "readiness did not echo the planning policy",
    )?;
    Ok(server)
}

fn inventory(fixture: &Fixture, slot: usize) -> Result<(Vec<Won>, [u64; ROWS])> {
    let won = fixture::inspect(&fixture.dirs[slot + 3], fixture.store)?;
    let lengths = fixture::lengths(&won)?;
    Ok((won, lengths))
}

fn installed(peer: &mut Peer, f: &Fixture, control: &Control, anchor: usize) -> Result<Plan> {
    let plan = fixture::plan(peer, f.store)?;
    let packing = fixture::status(peer)?;
    ensure(
        packing.store_id == f.store
            && packing.head == fixture::HEAD
            && packing.through == THROUGH
            && packing.mode == plan.mode.label()
            && packing.packed_layout
            && packing.batches == 1
            && packing.transactions == THROUGH
            && packing.independent == 2
            && packing.temporal == 1
            && packing.input_bytes == control.compact_stored
            && packing.output_bytes == plan.output_bytes
            && packing.anchor_bytes == control.dense_lengths[anchor]
            && plan.independent_bytes == control.dense_stored,
        "the planner and packing counters disagree with the controls",
    )?;
    Ok(plan)
}

fn point_spans(fixture: &Fixture, peer: &mut Peer, at: u64) -> Result<u64> {
    let (answer, spans) = answers::spans(peer, fixture.store, &answers::question(fixture, at))?;
    ensure(
        answer == answers::expected(&fixture.view, at)?,
        "a span probe changed its answer",
    )?;
    Ok(spans)
}

pub(super) fn planned(
    run: &mut Run<'_>,
    f: &Fixture,
    control: &Control,
    first: &First,
) -> Result<Decision> {
    let server = open(run, f, 0, FRAME_PACKING_PLANNED, "plan-planned.log")?;
    let mut peer = server.connect()?;
    for n in 4..=fixture::HEAD {
        f.append(&mut peer, n)?;
    }
    fixture::wait_sealed(&mut peer, f.store)?;
    fixture::wait_routed(&mut peer, f.store)?;
    fixture::wait_index(&mut peer, f.store)?;
    let plan = installed(&mut peer, f, control, 0)?;
    ensure(
        plan.mode == Mode::Planned
            && plan.through == THROUGH
            && plan.capacity == 0
            && plan.observations == 0
            && plan.candidates == CANDIDATES
            && plan.selected == 1
            && plan.candidate_reads == 0
            && plan.selected_reads == 0,
        "the size-only plan reported another snapshot",
    )?;
    let answers = answers::capture(f, &mut peer)?;
    let middle_spans = point_spans(f, &mut peer, 2)?;
    let last_spans = point_spans(f, &mut peer, 3)?;
    ensure(
        middle_spans == 2 && last_spans == 1,
        "the size-only middle did not reference the first version",
    )?;
    for _ in 0..HITS {
        answers_match(f, &mut peer, 2)?;
    }
    let plan_after = fixture::plan(&mut peer, f.store)?;
    ensure(
        plan_after == plan,
        "late reads changed a sealed size-only plan",
    )?;
    drop(peer);
    server.kill_counted(run)?;

    let (won, lengths) = inventory(f, 0)?;
    ensure(
        won[0].codec == 3 && won[1].codec == 4 && won[1].anchor == Some(1) && won[2].codec == 3,
        "the size-only copy did not reference exactly the second version",
    )?;
    ensure(
        won[0].digest == control.dense_digests[0] && won[2].digest == control.dense_digests[2],
        "the size-only copy changed an independent body",
    )?;
    ensure(
        won[1].digest == first.digest
            && lengths == first.lengths
            && lengths[0] == control.dense_lengths[0]
            && lengths[2] == control.dense_lengths[2],
        "the size-only copy does not match the independent control or the first link",
    )?;
    ensure(
        control.dense_lengths[1].checked_sub(lengths[1]) == Some(plan.saved_bytes),
        "the size-only saving is not the first gain",
    )?;
    Ok(Decision {
        plan,
        plan_after,
        lengths,
        middle_spans,
        last_spans: Some(last_spans),
        answers,
    })
}

pub(super) fn adaptive(run: &mut Run<'_>, f: &Fixture, control: &Control) -> Result<Decision> {
    let fork = run
        .cmd(vec![
            "fork".into(),
            f.adaptive.clone(),
            "planheat".into(),
            "--from=main".into(),
            "--at=2".into(),
        ])?
        .0;
    let branch = crate::check_store::compare::parse_store_id(&fork["branch_id"])
        .map_err(|why| invalid(&why))?;
    let server = open(run, f, 1, FRAME_PACKING_ADAPTIVE, "plan-adaptive.log")?;
    let mut peer = server.connect()?;
    for _ in 0..HITS {
        answers_match(f, &mut peer, 2)?;
    }
    // Absent, branch and scan reads are not successful main-version points.
    ensure(
        peer.rpc(json!({
            "op":"point","cut":f.cut(2),"entity":"/packingplan/missing","selector":"latest"
        }))?
        .is_null(),
        "the absent point returned a version",
    )?;
    let page = peer.rpc(json!({
        "op":"feed","cut":f.cut(2),"after":0,
        "limits":{"rows":4,"bytes":1024*1024,"examined":16}
    }))?;
    ensure(
        page["items"]
            .as_array()
            .is_some_and(|items| items.len() == 2),
        "the scan control did not page two main transactions",
    )?;
    let branch_cut = json!({
        "store_id":f.store,"branch":"planheat","branch_id":branch,"sequence":2
    });
    ensure(
        !peer
            .rpc(json!({
                "op":"point","cut":branch_cut,"entity":fixture::ENTITY,"selector":"latest"
            }))?
            .is_null(),
        "the branch point control returned no version",
    )?;
    for n in 4..=fixture::HEAD {
        f.append(&mut peer, n)?;
    }
    fixture::wait_sealed(&mut peer, f.store)?;
    fixture::wait_routed(&mut peer, f.store)?;
    fixture::wait_index(&mut peer, f.store)?;
    let plan = installed(&mut peer, f, control, 1)?;
    ensure(
        plan.mode == Mode::Adaptive
            && plan.through == THROUGH
            && plan.capacity == CAPACITY
            && plan.observations == HITS
            && plan.resident == HITS
            && plan.candidates == CANDIDATES
            && plan.selected == 1
            && plan.candidate_reads == HITS
            && plan.selected_reads == 0,
        "the adaptive plan did not snapshot the middle hits",
    )?;
    let answers = answers::capture(f, &mut peer)?;
    let middle_spans = point_spans(f, &mut peer, 2)?;
    let last_spans = point_spans(f, &mut peer, 3)?;
    ensure(
        middle_spans == 1 && last_spans == 2,
        "the hot middle was not protected instead of the last version",
    )?;
    let plan_after = fixture::plan(&mut peer, f.store)?;
    ensure(
        plan_after
            == Plan {
                observations: HITS + answers.len() + 2,
                resident: HITS + answers.len() + 2,
                ..plan
            },
        "late reads or a later window changed the sealed adaptive decision",
    )?;
    server.finish(run)?;

    let (won, lengths) = inventory(f, 1)?;
    ensure(
        won[0].codec == 3 && won[1].codec == 3 && won[2].codec == 4 && won[2].anchor == Some(2),
        "the last version is not a reference to the middle",
    )?;
    ensure(
        won[0].digest == control.dense_digests[0] && won[1].digest == control.dense_digests[1],
        "the adaptive copy changed an independent body",
    )?;
    ensure(
        lengths[0] == control.dense_lengths[0]
            && lengths[1] == control.dense_lengths[1]
            && lengths[2] < control.dense_lengths[2],
        "the adaptive copy changed a version that must stay independent",
    )?;
    ensure(
        plan.saved_bytes == control.dense_lengths[2] - lengths[2]
            && plan.saved_bytes < plan.greedy_saved_bytes,
        "the adaptive saving is not the last gain below temporal greed",
    )?;
    Ok(Decision {
        plan,
        plan_after,
        lengths,
        middle_spans,
        last_spans: Some(last_spans),
        answers,
    })
}

pub(super) fn cold(
    run: &mut Run<'_>,
    f: &Fixture,
    control: &Control,
    first: &First,
) -> Result<Decision> {
    let server = open(run, f, 2, FRAME_PACKING_ADAPTIVE, "plan-cold.log")?;
    let mut peer = server.connect()?;
    for n in 4..=fixture::HEAD {
        f.append(&mut peer, n)?;
    }
    fixture::wait_sealed(&mut peer, f.store)?;
    fixture::wait_routed(&mut peer, f.store)?;
    fixture::wait_index(&mut peer, f.store)?;
    let plan = installed(&mut peer, f, control, 0)?;
    ensure(
        plan.mode == Mode::Adaptive
            && plan.capacity == CAPACITY
            && plan.observations == 0
            && plan.candidate_reads == 0
            && plan.selected == 1,
        "the demand-free adaptive plan counted observations",
    )?;
    let answers = answers::capture(f, &mut peer)?;
    let middle_spans = point_spans(f, &mut peer, 2)?;
    ensure(
        middle_spans == 2,
        "the cold decision did not keep the first link",
    )?;
    let plan_after = fixture::plan(&mut peer, f.store)?;
    ensure(
        plan_after
            == Plan {
                observations: answers.len() + 1,
                resident: answers.len() + 1,
                ..plan
            },
        "late observations changed a cold decision",
    )?;
    server.finish(run)?;

    let (won, lengths) = inventory(f, 2)?;
    ensure(
        won[1].codec == 4
            && won[1].anchor == Some(1)
            && won[1].digest == first.digest
            && lengths == first.lengths
            && won[0].digest == control.dense_digests[0]
            && won[2].digest == control.dense_digests[2]
            && lengths[0] == control.dense_lengths[0]
            && lengths[2] == control.dense_lengths[2]
            && control.dense_lengths[1].checked_sub(lengths[1]) == Some(plan.saved_bytes),
        "the demand-free adaptive decision differs from temporal greed",
    )?;
    Ok(Decision {
        plan,
        plan_after,
        lengths,
        middle_spans,
        last_spans: None,
        answers,
    })
}
